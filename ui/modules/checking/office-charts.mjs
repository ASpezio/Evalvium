/** Passive SVG preview of the saved Office chart data. No formula evaluation. */
let chartId=0;
const DV_PAL = ["#4472c4", "#ed7d31", "#a5a5a5", "#ffc000", "#5b9bd5", "#70ad47", "#264478", "#9e480e", "#636363", "#997300"];
const MAX_POINTS = 500, MAX_SERIES = 10;
/** @typedef {{name?:string,kind?:string,vals:(number|string|null)[],cats?:string[],xs?:(number|string|null)[],color?:string,pointColors?:Record<string,string>,marker?:string,markerSize?:number,lineColor?:string,lineHidden?:boolean,smooth?:boolean,markerColor?:string,scatterStyle?:string,dataLabels?:LabelOptions}} OfficeSeries */
/** @typedef {{min?:number,max?:number,majorUnit?:number,title?:string,format?:string,grid?:boolean,gridDash?:boolean}} OfficeAxis */
/** @typedef {{value?:boolean,category?:boolean,percent?:boolean,showValue?:boolean,showCatName?:boolean,showPercent?:boolean,format?:string}} LabelOptions */
/** @typedef {{path:string[],value:number,color?:string}} TreePoint */
/** @typedef {{title?:string,type:string,source?:string,grouping?:string,series?:OfficeSeries[],palette?:string[],hasLegend?:boolean,axis?:OfficeAxis,xAxis?:OfficeAxis,tree?:TreePoint[],treeLabel?:'none'|'banner'|'overlapping',treeSkipped?:number,treeDataLabels?:LabelOptions,unsupported?:string,categoryAxis?:{reverse?:boolean,title?:string},scatterStyle?:string,legendPosition?:string,dataLabels?:LabelOptions}} OfficeChart */
/** @typedef {{lo:number,hi:number,ticks:number[]}} Scale */
/** @typedef {{x:number,y:number,w:number,h:number}} Rect */
/** @typedef {{label:string,path:string[],weight:number,children:TreeNode[],point?:TreePoint}} TreeNode */

/** @param {unknown} v @returns {number|null} */
function num(v) {
  if (typeof v === "string" && !/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?$/u.test(v.trim())) return null;
  if (typeof v !== "number" && typeof v !== "string") return null;
  const n=Number(v);
  return Number.isFinite(n) ? n : null;
}
/** @param {number|null} n @param {boolean} [exact] */
function fmt(n,exact=false) {
  if(n==null)return "";
  const s=exact ? String(n) : n!==0 && (Math.abs(n)<.001 || Math.abs(n)>1e12) ? n.toExponential(2) : String(Math.round(n*1000)/1000);
  return s.replace(".",uiText(",","."));
}
/** Approximate the common Office tick formats from saved metadata, not formulas.
 * @param {number} v @param {OfficeAxis|undefined} axis */
function tickLabel(v,axis){
  const form=axis?.format;
  if(!form || form==="General"||form.length>160)return fmt(v);
  // A format code is data, never passed to CSS/HTML. Unsupported custom
  // date/time, condition and fraction formats retain the plain number.
  const positive=form.split(";")[0];
  const clean=positive.replace(/"[^"]*"/g,"").replace(/\[[^\]]*\]/g,"").replace(/\\./g,"");
  if(/[ymdhis]/i.test(clean))return fmt(v);
  const dec=clean.match(/\.([0#?]+)/)?.[1];
  const percent=clean.includes("%");
  const grouping=/#,##[0#?]/.test(clean);
  const symbols=positive.replace(/\[\$([^\]-]*)(?:-[^\]]*)?\]/g,"$1");
  const cur=symbols.match(/[₽€£$¥]/)?.[0]||"";
  if(!/[0#?]/.test(clean))return fmt(v);
  const n=percent?v*100:v;
  if(!Number.isFinite(n))return fmt(v);
  const precision=dec?Math.min(dec.length,8):0;
  let text=new Intl.NumberFormat(uiText("ru-RU","en-US"),{useGrouping:grouping,minimumFractionDigits:Math.min((dec?.match(/0/g)||[]).length,precision),maximumFractionDigits:precision}).format(n);
  if(percent)text+="%";
  if(cur)text=symbols.indexOf(cur)<symbols.search(/[0#?]/)?cur+text:text+" "+cur;
  return text;
}
/** @param {Scale} scale @param {OfficeAxis|undefined} axis @param {number} font */
function tickWidth(scale,axis,font){
  return Math.min(115,Math.max(28,...scale.ticks.map(v=>Array.from(tickLabel(v,axis)).length*font*.57+4)));
}
/** @param {OfficeAxis|undefined} axis */
function gridStroke(axis){return axis?.grid===false?"":` stroke="#ddd"${axis?.gridDash?' stroke-dasharray="4 3"':""}`;}
/** @param {LabelOptions|undefined} options @param {string} category @param {number} value @param {number} [share] */
function labelText(options,category,value,share){
  if(!options)return "";
  const parts=[];
  if(options.category||options.showCatName)parts.push(category);
  if(options.value||options.showValue)parts.push(options.format?tickLabel(value,{format:options.format}):fmt(value,true));
  if((options.percent||options.showPercent)&&share!=null)parts.push(tickLabel(share,{format:options.format?.includes("%")?options.format:"0%"}));
  return parts.filter(Boolean).join(" · ");
}
/** @param {unknown} c */
function color(c){return typeof c==="string" && /^#[\da-fA-F]{6}$/u.test(c)?c:null;}
/** @param {OfficeSeries} s @param {number} i @param {string} fallback */
function pointColor(s,i,fallback){return color(s.pointColors?.[String(i)]) || fallback;}
/** @param {string} text @param {number} size */
function shorten(text,size){
  const chars=Array.from(text);
  return chars.length>size?chars.slice(0,Math.max(1,size-1)).join("")+"…":text;
}
/** @param {string} reason @param {OfficeChart|null} ch @param {(text:string)=>string} esc */
function unavailable(reason,ch,esc) {
  const title=ch?.title || uiText("диаграмма","chart");
  return `<div class="dv-noimg" role="note" style="white-space:normal;overflow-wrap:anywhere;max-width:100%;text-align:center"><strong>${esc(title)}</strong><br>${esc(reason)}<br>${uiText("Откройте оригинал для точного просмотра.","Open the original for an exact view.")}</div>`;
}
/** @param {number[]} values @param {OfficeAxis} axis @param {boolean} zero @param {number} ticks */
function scale(values,axis,zero,ticks) {
  if(!values.length)return null;
  let lo=axis.min ?? Math.min(...values, ...(zero?[0]:[])), hi=axis.max ?? Math.max(...values,...(zero?[0]:[]));
  if(!Number.isFinite(lo)||!Number.isFinite(hi))return null;
  if(hi===lo){
    const delta=Math.max(Math.abs(lo)*.05,1e-12);
    if(axis.min==null)lo-=delta;
    if(axis.max==null)hi+=delta;
    if(zero && lo<0 && values.every(v=>v>=0) && axis.min==null)lo=0;
  }
  const span=hi-lo;
  if(!(span>0) || !Number.isFinite(span))return null;
  const raw=span/ticks, p=10**Math.floor(Math.log10(raw));
  if(!(raw>0)||!(p>0))return null;
  const explicit=axis.majorUnit;
  const step=typeof explicit==="number"&&Number.isFinite(explicit)&&explicit>=span/64&&explicit>0?explicit:
    ([1,2,2.5,5,10].map(k=>k*p).find(k=>k>=raw) || raw);
  if(axis.min==null)lo=Math.floor(lo/step)*step;
  if(axis.max==null)hi=Math.ceil(hi/step)*step;
  if(!(hi>lo)||!Number.isFinite(hi-lo))return null;
  const marks=[];
  for(let i=0,count=Math.min(65,Math.floor((hi-lo)/step+1e-8));i<=count;i++){
    const v=lo+i*step;
    if(Number.isFinite(v))marks.push(v);
  }
  return {lo,hi,ticks:marks};
}
/** @param {number} v @param {Scale} axis */
function ratio(v,axis){
  // Out-of-scale data is clipped; never generate infinite SVG geometry.
  return Math.max(-10000,Math.min(10000,(v-axis.lo)/(axis.hi-axis.lo)));
}
/** @param {number} W @param {number} H @param {string} content */
function svg(W,H,content){
  return `<svg class="dv-chart" viewBox="0 0 ${W} ${H}" width="${W}" height="${H}" font-family="Calibri, Carlito, Segoe UI, sans-serif">${content}</svg>`;
}
/** @param {{label:string,color:string}[]} entries @param {number} W @param {number} y @param {(text:string)=>string} esc */
function legend(entries,W,y,esc){
  // A bounded one-line legend. Full labels are retained in the data marks.
  const shown=entries.slice(0,Math.max(1,Math.min(12,Math.floor(W/52))));
  if(!shown.length)return "";
  const w=(W-12)/shown.length;
  return shown.map((e,i)=>{
    const x=6+w*i;
    return `<g><title>${esc(e.label)}</title><rect x="${x+4}" y="${y-9}" width="9" height="9" fill="${e.color}"/><text x="${x+17}" y="${y}" font-size="10" fill="#333">${esc(shorten(e.label,Math.max(1,Math.floor((w-18)/6))))}</text></g>`;
  }).join("");
}

/** @param {OfficeChart} ch @param {{label:string,color:string}[]} entries @param {number} W @param {number} H @param {number} top @param {number} bottom @param {(text:string)=>string} esc */
function legendBox(ch,entries,W,H,top,bottom,esc){
  const side=ch.legendPosition;
  const has=entries.length>0;
  if(!has)return {left:0,right:0,top:0,bottom:0,html:""};
  if(side==="l"||side==="r"||side==="tr"){
    const width=Math.min(W*.32,Math.max(70,Math.min(155,24+Math.max(...entries.map(e=>Array.from(e.label).length))*6.2)));
    const x=side==="l"?5:W-width+3;
    const available=Math.max(1,Math.floor((H-top-bottom-5)/16));
    const shown=entries.slice(0,available);
    const y=side==="tr"?top+9:top+(H-top-bottom-shown.length*16)/2+11;
    const html=shown.map((e,i)=>`<g><title>${esc(e.label)}</title><rect x="${x+4}" y="${y+i*16-9}" width="10" height="10" fill="${e.color}"/><text x="${x+18}" y="${y+i*16}" font-size="10" fill="#333">${esc(shorten(e.label,Math.max(2,Math.floor((width-21)/6))))}</text></g>`).join("");
    return {left:side==="l"?width:0,right:side==="l"?0:width,top:0,bottom:0,html};
  }
  if(side==="t")return {left:0,right:0,top:19,bottom:0,html:legend(entries,W,top+10,esc)};
  return {left:0,right:0,top:0,bottom:22,html:legend(entries,W,H-bottom-6,esc)};
}
/** @param {string|undefined} name @param {number} x @param {number} y @param {boolean} vertical @param {number} space @param {(text:string)=>string} esc */
function axisTitle(name,x,y,vertical,space,esc){
  return name?`<text x="${x}" y="${y}"${vertical?` transform="rotate(-90 ${x} ${y})"`:""} text-anchor="middle" font-size="11" fill="#333">${esc(shorten(name,Math.max(4,Math.floor(space/6.5))))}</text>`:"";
}
/** @param {OfficeSeries} s @param {number} i @param {number} x @param {number} y @param {string} fill @param {string} tip @param {boolean} [scatterMark] @param {{x:number,y:number}} [data] */
function marker(s,i,x,y,fill,tip,scatterMark=false,data){
  if(s.marker==="none")return "";
  const radius=Math.min(14,Math.max(1,typeof s.markerSize==="number"&&Number.isFinite(s.markerSize)?s.markerSize*2/3:scatterMark?3.5:2.5));
  const col=pointColor(s,i,color(s.markerColor)||fill);
  const attrs=scatterMark&&data?` class="dv-scatter-point" data-x="${data.x}" data-y="${data.y}" data-px="${x}" data-py="${y}"`:"";
  const t=`<title>${tip}</title>`;
  switch(s.marker){
    case "diamond":return `<polygon${attrs} points="${x},${y-radius} ${x+radius},${y} ${x},${y+radius} ${x-radius},${y}" fill="${col}">${t}</polygon>`;
    case "square":return `<rect${attrs} x="${x-radius}" y="${y-radius}" width="${radius*2}" height="${radius*2}" fill="${col}">${t}</rect>`;
    case "triangle":return `<polygon${attrs} points="${x},${y-radius} ${x-radius},${y+radius} ${x+radius},${y+radius}" fill="${col}">${t}</polygon>`;
    case "x":return `<path${attrs} d="M${x-radius},${y-radius}L${x+radius},${y+radius} M${x-radius},${y+radius}L${x+radius},${y-radius}" stroke="${col}" stroke-width="1.5" fill="none">${t}</path>`;
    case "plus":return `<path${attrs} d="M${x-radius},${y}H${x+radius} M${x},${y-radius}V${y+radius}" stroke="${col}" stroke-width="1.5" fill="none">${t}</path>`;
    case "dash":return `<path${attrs} d="M${x-radius},${y}H${x+radius}" stroke="${col}" stroke-width="1.5" fill="none">${t}</path>`;
    case "star":return `<path${attrs} d="M${x-radius},${y}H${x+radius} M${x},${y-radius}V${y+radius} M${x-radius*.7},${y-radius*.7}L${x+radius*.7},${y+radius*.7} M${x-radius*.7},${y+radius*.7}L${x+radius*.7},${y-radius*.7}" stroke="${col}" stroke-width="1.2" fill="none">${t}</path>`;
    default:return `<circle${attrs} cx="${x}" cy="${y}" r="${s.marker==="dot"?Math.min(1.5,radius):radius}" fill="${col}">${t}</circle>`;
  }
}
/** @param {{x:number,y:number}[]} points */
function smoothPath(points){
  if(!points.length)return "";
  let d=`M${points[0].x},${points[0].y}`;
  for(let i=0;i<points.length-1;i++){
    const a=points[Math.max(0,i-1)],b=points[i],c=points[i+1],e=points[Math.min(points.length-1,i+2)];
    // Catmull-Rom interpolation in saved series order. This is a geometric
    // approximation, not an interpolation of the numerical input values.
    d+=` C${b.x+(c.x-a.x)/6},${b.y+(c.y-a.y)/6} ${c.x-(e.x-b.x)/6},${c.y-(e.y-b.y)/6} ${c.x},${c.y}`;
  }
  return d;
}

/** @param {TreeNode[]} nodes @param {Rect} box @returns {{node:TreeNode,box:Rect}[]} */
function squarify(nodes,box){
  // Stable largest-first layout; every rectangle has its exact fraction of
  // its parent's available area. No guessed or artificial minimum weights.
  if(!(box.w>0 && box.h>0))return [];
  const sum=nodes.reduce((a,n)=>a+n.weight,0);
  if(!(sum>0))return [];
  const entries=nodes.map(node=>({node,area:box.w*box.h*(node.weight/sum)})).sort((a,b)=>b.area-a.area);
  /** @type {{node:TreeNode,box:Rect}[]} */
  const out=[];
  let x=box.x,y=box.y,w=box.w,h=box.h;
  let i=0;
  while(i<entries.length && w>0 && h>0){
    const side=Math.min(w,h), side2=side*side;
    let end=i+1, total=entries[i].area;
    if(!(total>0))break;
    const max=total;
    /** @param {number} s @param {number} min */
    const worst=(s,min)=>Math.max(side2*max/(s*s),s*s/(side2*min));
    while(end<entries.length && entries[end].area>0 && worst(total+entries[end].area,entries[end].area)<=worst(total,entries[end-1].area)){
      total+=entries[end++].area;
    }
    const last=end===entries.length;
    if(w>=h){
      const rw=last?w:Math.min(w,total/h);
      let cy=y;
      for(let j=i;j<end;j++){
        const rh=j===end-1?Math.max(0,y+h-cy):Math.min(y+h-cy,entries[j].area/rw);
        if(rw>0 && rh>0)out.push({node:entries[j].node,box:{x,y:cy,w:rw,h:rh}});
        cy+=rh;
      }
      x+=rw;w=Math.max(0,w-rw);
    }else{
      const rh=last?h:Math.min(h,total/w);
      let cx=x;
      for(let j=i;j<end;j++){
        const rw=j===end-1?Math.max(0,x+w-cx):Math.min(x+w-cx,entries[j].area/rh);
        if(rw>0 && rh>0)out.push({node:entries[j].node,box:{x:cx,y,w:rw,h:rh}});
        cx+=rw;
      }
      y+=rh;h=Math.max(0,h-rh);
    }
    i=end;
  }
  return out;
}
/** @param {OfficeChart} ch @param {number} W @param {number} H @param {string[]} palette @param {string} title @param {number} top @param {(text:string)=>string} esc */
function treemap(ch,W,H,palette,title,top,esc){
  const rows=ch.tree;
  if(!rows?.length || rows.length>MAX_POINTS || rows.some(r=>!r || !Array.isArray(r.path)||!r.path.length || r.path.length>16 || r.path.some(x=>typeof x!=="string"||!x.trim()) || !Number.isFinite(r.value) || r.value<0))
    return unavailable(uiText("Нет достоверных данных для древовидной диаграммы.","No reliable data for this treemap."),ch,esc);
  const max=Math.max(...rows.map(r=>r.value));
  if(!(max>0))return unavailable(uiText("Нет положительных значений для древовидной диаграммы.","No positive values for this treemap."),ch,esc);
  /** @type {TreeNode} */
  const root={label:"",path:[],weight:0,children:[]};
  for(const entry of rows){
    if(entry.value===0)continue; // a zero has no drawable area
    const weight=entry.value/max;
    if(!(weight>0))return unavailable(uiText("Диапазон размеров не позволяет точно расположить области.","The value range cannot be laid out reliably."),ch,esc);
    let at=root; at.weight+=weight;
    for(let i=0;i<entry.path.length;i++){
      const label=entry.path[i];
      if(i===entry.path.length-1){
        // Repeated complete paths remain separate source points.
        at.children.push({label,path:entry.path,weight,children:[],point:entry});
        break;
      }
      let next=at.children.find(n=>!n.point&&n.label===label);
      if(!next){next={label,path:entry.path.slice(0,i+1),weight:0,children:[]};at.children.push(next);}
      next.weight+=weight;at=next;
    }
  }
  const groups=root.children;
  const legendItems=ch.hasLegend?groups.map((g,i)=>({label:g.label,color:color(g.point?.color)||palette[i%palette.length]})):[];
  const skipped=Math.max(0,Number.isSafeInteger(ch.treeSkipped)?Number(ch.treeSkipped):0)+rows.filter(r=>r.value===0).length;
  const lg=legendBox(ch,legendItems,W,H,top,skipped?24:12,esc);
  const plot={x:7+lg.left,y:top+lg.top,w:W-14-lg.left-lg.right,h:H-top-lg.top-(skipped?30:18)-lg.bottom};
  const notes=uiText("Области по сохранённым данным; расположение приближённое.","Areas from stored data; approximate layout.");
  const zeroNote=skipped?uiText("Пропущено пустых или нулевых значений: ","Blank or zero values omitted: ")+skipped:"";
  let drawing="";
  let leaves=0;
  /** @param {TreeNode} node @param {Rect} b @param {string} col */
  const draw=(node,b,col)=>{
    if(node.point){
      leaves++;
      const fill=color(node.point.color)||col;
      const tooltip=esc(node.path.join(" → ")) + ": " + fmt(node.point.value,true);
      let label="";
      const opts=ch.treeDataLabels;
      // Preserve the usual leaf label if the source lacks a visibility flag;
      // explicitly hidden names must not reappear as labels. Tooltips stay exact.
      const display=opts?labelText({...opts,category:opts.category??opts.showCatName??true,showCatName:false},node.label,node.point.value,node.weight/root.weight):node.label;
      if(display&&b.w>=31 && b.h>=20){
        const chars=Math.max(1,Math.floor((b.w-10)/6.7));
        const labelColor=parseInt(fill.slice(1,3),16)*.299+parseInt(fill.slice(3,5),16)*.587+parseInt(fill.slice(5,7),16)*.114>152?"#202020":"#fff";
        label=`<text x="${b.x+4}" y="${b.y+b.h-5}" fill="${labelColor}" font-size="10" pointer-events="none">${esc(shorten(display,chars))}</text>`;
      }
      drawing+=`<g class="dv-tree-leaf"><title>${tooltip}</title><rect x="${b.x}" y="${b.y}" width="${b.w}" height="${b.h}" fill="${fill}" stroke="#fff" stroke-width=".8"/>${label}</g>`;
      return;
    }
    for(const child of squarify(node.children,b))draw(child.node,child.box,col);
    const label=b.w>=36&&b.h>=30&&ch.treeLabel!=="none";
    const name=esc(shorten(node.label,Math.max(1,Math.floor((b.w-10)/7))));
    drawing+=`<g class="dv-tree-group"><title>${esc(node.path.join(" → "))}</title><rect x="${b.x}" y="${b.y}" width="${b.w}" height="${b.h}" fill="none" stroke="#fff" stroke-width="2" pointer-events="none"/>${label?`<rect x="${b.x+1}" y="${b.y+1}" width="${Math.max(0,ch.treeLabel==="banner"?b.w-2:Math.min(b.w-2,Math.max(35,Array.from(node.label).length*7+6)))}" height="15" fill="#202020" opacity=".58" pointer-events="none"/><text x="${b.x+4}" y="${b.y+12}" font-size="10" font-weight="600" fill="#fff" pointer-events="none">${name}</text>`:""}</g>`;
  };
  for(const group of squarify(groups,plot))draw(group.node,group.box,palette[groups.indexOf(group.node)%palette.length]);
  if(leaves!==rows.filter(r=>r.value>0).length)
    return unavailable(uiText("Диапазон размеров не позволяет показать все положительные значения.","The value range is too large to show all positive values."),ch,esc);
  return svg(W,H,`<desc>${esc(notes+(zeroNote?" "+zeroNote:""))}</desc>${title}${drawing}${lg.html}<text x="${W/2}" y="${H-(skipped?16:4)}" font-size="9" text-anchor="middle" fill="#555">${esc(shorten(notes,Math.floor((W-10)/5)))}</text>${zeroNote?`<text x="${W/2}" y="${H-4}" font-size="9" text-anchor="middle" fill="#555">${esc(shorten(zeroNote,Math.floor((W-10)/5)))}</text>`:""}`);
}

/** @param {OfficeChart} ch @param {OfficeSeries[]} ser @param {number} W @param {number} H @param {string[]} palette @param {string} title @param {number} top @param {(text:string)=>string} esc */
function scatter(ch,ser,W,H,palette,title,top,esc){
  // Keep the original data order, including holes, so lines cannot bridge
  // missing observations or reorder unsorted X values.
  const points=ser.map(s=>s.vals.map((v,i)=>{
    const x=num(s.xs?.[i] ?? (["xlsx","pptx"].includes(ch.source||"")?null:s.cats?.[i])),y=num(v);
    return x==null||y==null?null:{x,y,i};
  }));
  const all=points.flat().filter(/** @returns {p is {x:number,y:number,i:number}} */ p=>p!=null);
  if(!all.length)return unavailable(uiText("Нет сохранённых числовых пар X и Y для точечной диаграммы.","No saved numeric X/Y pairs for this scatter chart."),ch,esc);
  const xa=scale(all.map(p=>p.x),ch.xAxis||{},false,5),ya=scale(all.map(p=>p.y),ch.axis||{},false,5);
  if(!xa||!ya)return unavailable(uiText("Не удалось определить числовой диапазон осей.","The numeric axis range is unavailable."),ch,esc);
  const showLeg=ch.hasLegend??ser.length>1;
  const lg=legendBox(ch,showLeg?ser.map((s,i)=>({label:s.name||uiText("Ряд ","Series ")+(i+1),color:color(s.lineColor)||color(s.color)||palette[i%palette.length]})):[],W,H,top,0,esc);
  const xTitle=ch.xAxis?.title, yTitle=ch.axis?.title;
  const pl=Math.max(42,tickWidth(ya,ch.axis,10)+9)+(yTitle?18:0)+lg.left,pr=Math.max(16,tickWidth(xa,ch.xAxis,10)/2+5)+lg.right,pt=top+lg.top,pb=34+(xTitle?16:0)+lg.bottom,iw=W-pl-pr,ih=H-pt-pb;
  if(iw<16||ih<16)return unavailable(uiText("Область построения слишком мала для подписей осей.","The plot area is too small for the axis labels."),ch,esc);
  /** @param {number} v */
  const vx=v=>pl+ratio(v,xa)*iw;
  /** @param {number} v */
  const vy=v=>pt+ih-ratio(v,ya)*ih;
  let g="";
  for(const v of ya.ticks){
    const stroke=gridStroke(ch.axis);
    if(stroke)g+=`<line x1="${pl}" x2="${pl+iw}" y1="${vy(v)}" y2="${vy(v)}"${stroke}/>`;
    g+=`<text x="${pl-6}" y="${vy(v)+3}" text-anchor="end" font-size="10" fill="#555">${esc(tickLabel(v,ch.axis))}</text>`;
  }
  for(const v of xa.ticks){
    const stroke=gridStroke(ch.xAxis);
    if(stroke)g+=`<line x1="${vx(v)}" x2="${vx(v)}" y1="${pt}" y2="${pt+ih}"${stroke}/>`;
    g+=`<text x="${vx(v)}" y="${pt+ih+14}" text-anchor="middle" font-size="10" fill="#555">${esc(tickLabel(v,ch.xAxis))}</text>`;
  }
  const clip="office-plot-"+ ++chartId;
  g+=`<defs><clipPath id="${clip}"><rect x="${pl}" y="${pt}" width="${iw}" height="${ih}"/></clipPath></defs><g clip-path="url(#${clip})">`;
  let smoothed=false;
  points.forEach((list,i)=>{
    const s=ser[i],col=color(s.color)||palette[i%palette.length],lineCol=color(s.lineColor)||col,style=s.scatterStyle||ch.scatterStyle||"marker";
    const line=!s.lineHidden&&["line","lineMarker","smooth","smoothMarker"].includes(style),smooth=s.smooth??style.startsWith("smooth"),mark=["marker","lineMarker","smoothMarker"].includes(style)||!!s.marker&&s.marker!=="none";
    /** @type {{x:number,y:number}[][]} */
    const segs=[];
    /** @type {{x:number,y:number}[]} */
    let part=[];
    for(const p of list){
      if(p)part.push({x:vx(p.x),y:vy(p.y)});
      else if(part.length){segs.push(part);part=[];}
    }
    if(part.length)segs.push(part);
    if(line)for(const pts of segs)if(pts.length>1){
      if(smooth){smoothed=true;g+=`<path class="dv-scatter-line" d="${smoothPath(pts)}" fill="none" stroke="${lineCol}" stroke-width="1.8"/>`;}
      else g+=`<polyline class="dv-scatter-line" points="${pts.map(p=>`${p.x},${p.y}`).join(" ")}" fill="none" stroke="${lineCol}" stroke-width="1.8"/>`;
    }
    if(mark)for(const p of list)if(p)g+=marker(s,p.i,vx(p.x),vy(p.y),col,`${esc(s.name||"")} X: ${fmt(p.x,true)}; Y: ${fmt(p.y,true)}`,true,p);
  });
  g+=`</g><line x1="${pl}" x2="${pl+iw}" y1="${pt+ih}" y2="${pt+ih}" stroke="#888"/><line x1="${pl}" x2="${pl}" y1="${pt}" y2="${pt+ih}" stroke="#888"/>`;
  g+=axisTitle(xTitle,pl+iw/2,pt+ih+30,false,iw,esc)+axisTitle(yTitle,lg.left+12,pt+ih/2,true,ih,esc);
  const omitted=points.reduce((sum,list)=>sum+list.filter(p=>p==null).length,0);
  const note=(smoothed?uiText("Сглаженная линия приблизительна; точки соответствуют сохранённым X и Y. ","Smoothed line is approximate; points use the saved X and Y. "):"")+
      (omitted?uiText("Пропущено неполных числовых пар: ","Incomplete numeric pairs omitted: ")+omitted:"");
  return svg(W,H,(note?`<desc>${esc(note.trim())}</desc>`:"")+title+g+lg.html);
}

/** @typedef {{raw:number,start:number,end:number,share?:number}} StackSegment */
/** @param {OfficeSeries[]} series @param {number} n @param {boolean} percent */
function stackSegments(series,n,percent){
  /** @type {(StackSegment|null)[][]} */
  const segments=series.map(()=>Array(n).fill(null));
  const extents=[0];
  let present=false;
  for(let i=0;i<n;i++){
    const vals=series.map(s=>num(s.vals[i]));
    // Categories are aligned by point index in a chart group. Avoid conflating
    // two different explicit labels for that same category.
    const labels=new Set(series.map(s=>s.cats?.[i]).filter(v=>v!=null&&v!==""));
    if(labels.size>1)return null;
    const max=Math.max(0,...vals.map(v=>Math.abs(v??0)));
    const denom=percent&&max>0?vals.map(v=>Math.abs(v??0)/max).reduce((sum,v)=>sum+v,0):0;
    let pos=0,neg=0;
    vals.forEach((v,j)=>{
      if(v==null)return;
      present=true;
      // Negative segments extend down/from the negative baseline, while
      // positive segments extend up/from the positive baseline. A percentage
      // is a share of the total magnitude; mixed signs retain their direction.
      const share=percent?(denom>0?v/max/denom:0):undefined;
      const delta=share??v,start=delta<0?neg:pos,end=start+delta;
      if(delta<0)neg=end;else pos=end;
      segments[j][i]={raw:v,start,end,share};
      extents.push(start,end);
    });
  }
  if(!present||extents.some(v=>!Number.isFinite(v)))return null;
  return {segments,extents};
}

/** @param {OfficeChart|null} ch @param {number} W @param {number} H @param {(text:string)=>string} esc */
export function officeChart(ch,W,H,esc){
  const empty=uiText("Нет доступных сохранённых данных.","No saved data is available.");
  if(!ch)return unavailable(empty,ch,esc);
  if(ch.unsupported){
    const why={
      chart_type:uiText("Тип диаграммы не поддерживается встроенным просмотрщиком.","This chart type is not supported by the built-in viewer."),
      chart_data:empty,
      chart_range:uiText("Не удалось прочитать все ссылки на ячейки диаграммы.","Not all chart cell references could be read."),
      chart_limits:uiText("Диаграмма слишком велика для полного встроенного просмотра.","The chart is too large for a complete preview."),
      chart_axis:uiText("Параметры осей не поддерживаются встроенным просмотрщиком.","These axis settings are not supported by the built-in viewer."),
      invalid_values:uiText("Данные нельзя корректно отобразить в этом виде диаграммы.","The values cannot be faithfully shown in this chart type."),
      missing_part:uiText("Внутренняя часть диаграммы отсутствует или повреждена.","The internal chart part is missing or damaged.")
    };
    return unavailable(why[/** @type {keyof typeof why} */(ch.unsupported)]||why.chart_type,ch,esc);
  }
  W=Math.max(260,Math.min(Number.isFinite(W)&&W>0?W:520,1400));
  H=Math.max(180,Math.min(Number.isFinite(H)&&H>0?H:300,900));
  const palette=ch.palette?.length?ch.palette.slice(0,MAX_POINTS).map((c,i)=>color(c)||DV_PAL[i%DV_PAL.length]):DV_PAL;
  const titleChars=Array.from(ch.title||"").length;
  const titleFont=Math.max(9,Math.min(14,(W-14)/(Math.max(1,titleChars)*.59)));
  const title=ch.title?`<text class="dv-chart-title" x="${W/2}" y="18" text-anchor="middle" font-size="${titleFont}" font-weight="600" fill="#222">${esc(shorten(ch.title,Math.max(12,Math.floor((W-14)/(titleFont*.59)))))}</text>`:"";
  const top=ch.title?30:12;
  if(ch.type==="treemap")return treemap(ch,W,H,palette,title,top,esc);
  const ser=ch.series;
  if(!ser?.length)return unavailable(empty,ch,esc);
  if(ser.length>MAX_SERIES||ser.some(s=>!Array.isArray(s.vals)||s.vals.length>MAX_POINTS||(s.cats?.length||0)>MAX_POINTS||(s.xs?.length||0)>MAX_POINTS))
    return unavailable(uiText("Диаграмма слишком велика для полного встроенного просмотра.","The chart is too large for a complete built-in preview."),ch,esc);
  const stacked=ch.grouping==="stacked"||ch.grouping==="percentStacked",percent=ch.grouping==="percentStacked";
  if(stacked&&(!["bar","hbar"].includes(ch.type)||ser.some(s=>(s.kind||ch.type)!==ch.type)))
    return unavailable(uiText("Такое сочетание рядов с накоплением не поддерживается.","This stacked combination of series is not supported."),ch,esc);
  if(ch.type==="scatter"){
    if(ser.some(s=>s.kind&&s.kind!=="scatter"))return unavailable(uiText("Сочетание типов диаграмм не поддерживается.","This combination of chart types is not supported."),ch,esc);
    return scatter(ch,ser,W,H,palette,title,top,esc);
  }
  const supported=["pie","doughnut","bar","hbar","line","area"];
  if(!supported.includes(ch.type)||ser.some(s=>!supported.includes(s.kind||ch.type)))return unavailable(uiText("Тип диаграммы не поддерживается встроенным просмотрщиком.","This chart type is not supported by the built-in viewer."),ch,esc);
  const ppt=ch.source!=="xlsx"&&typeof ch.hasLegend==="boolean";
  const tickFont=ppt?13:10,categoryFont=ppt?13:10.5;
  /** @type {string[]} */
  const cats=ser.reduce((a,s)=>s.cats&&s.cats.length>a.length?s.cats:a,/** @type {string[]} */([]));
  const n=Math.max(cats.length,...ser.map(s=>s.vals.length));
  const showLegend=(ch.hasLegend??(ser.length>1||ch.type==="pie"||ch.type==="doughnut"));
  let g="";
  if(ch.type==="pie"||ch.type==="doughnut"){
    const s0=ser[0],vals=s0.vals.map(num);
    if(ser.length!==1||vals.some(v=>v!=null&&v<0))return unavailable(uiText("Сохранённые значения нельзя корректно представить секторами.","The saved values cannot be faithfully represented as slices."),ch,esc);
    const max=Math.max(0,...vals.map(v=>v??0));
    if(!(max>0))return unavailable(empty,ch,esc);
    const weights=vals.map(v=>(v??0)/max),sum=weights.reduce((a,b)=>a+b,0);
    if(vals.some((v,i)=>v!=null&&v>0&&weights[i]===0))return unavailable(uiText("Диапазон размеров слишком широк для построения секторов.","The value range is too large to draw the slices."),ch,esc);
    const lg=legendBox(ch,showLegend?cats.map((c,i)=>({label:c,color:pointColor(s0,i,palette[i%palette.length])})):[],W,H,top,0,esc);
    const cw=W-lg.left-lg.right,chh=H-top-lg.top-lg.bottom;
    const cx=lg.left+cw/2,cy=top+lg.top+chh/2,r=Math.min(cw/2-9,chh/2-6),ri=ch.type==="doughnut"?r*.55:0;
    let a0=-Math.PI/2;
    weights.forEach((v,i)=>{
      const a1=a0+v/sum*Math.PI*2,big=a1-a0>Math.PI?1:0;
      /** @param {number} a @param {number} rr */
      const p=(a,rr)=>`${cx+rr*Math.cos(a)},${cy+rr*Math.sin(a)}`;
      const d=ri?`M${p(a0,r)} A${r},${r} 0 ${big} 1 ${p(a1,r)} L${p(a1,ri)} A${ri},${ri} 0 ${big} 0 ${p(a0,ri)}Z`:`M${cx},${cy} L${p(a0,r)} A${r},${r} 0 ${big} 1 ${p(a1,r)}Z`;
      const fill=pointColor(s0,i,palette[i%palette.length]);
      const tip=`${esc(cats[i]||"")}: ${fmt(vals[i],true)} (${Math.round(v/sum*100)} %)`;
      if(v>0&&v===sum)g+=`<circle cx="${cx}" cy="${cy}" r="${ri?(r+ri)/2:r/2}" fill="none" stroke="${fill}" stroke-width="${ri?r-ri:r}"><title>${tip}</title></circle>`;
      else if(v>0)g+=`<path d="${d}" fill="${fill}" stroke="#fff" stroke-width="1"><title>${tip}</title></path>`;
      if(v>0&&vals[i]!=null){
        const label=labelText(s0.dataLabels||ch.dataLabels,cats[i]||"",Number(vals[i]),v/sum),a=(a0+a1)/2;
        if(label&&v/sum>.035){const rr=(r+ri)/2;g+=`<text x="${cx+rr*Math.cos(a)}" y="${cy+rr*Math.sin(a)+3}" font-size="9" text-anchor="middle" fill="#111" stroke="#fff" stroke-width="2" paint-order="stroke">${esc(shorten(label,24))}</text>`;}
      }
      a0=a1;
    });
    return svg(W,H,title+g+lg.html);
  }
  if(ser.some(s=>["pie","doughnut"].includes(s.kind||ch.type)||(ch.type==="hbar")!==((s.kind||ch.type)==="hbar")))
    return unavailable(uiText("Сочетание типов диаграмм не поддерживается.","This combination of chart types is not supported."),ch,esc);
  const stack=stacked?stackSegments(ser,n,percent):null;
  if(stacked&&!stack)return unavailable(uiText("Сохранённые ряды нельзя точно совместить в диаграмме с накоплением.","The saved series cannot be aligned reliably for a stacked chart."),ch,esc);
  const all=stack?.extents||ser.flatMap(s=>s.vals.map(num)).filter(/** @returns {v is number} */ v=>v!=null);
  if(!all.length)return unavailable(empty,ch,esc);
  const valueAxis=percent?{...ch.axis,format:ch.axis?.format?.includes("%")?ch.axis.format:"0%",...(all.every(v=>v===0)&&ch.axis?.min==null&&ch.axis?.max==null?{min:0,max:1}:{})}:ch.axis||{};
  const axis=scale(all,valueAxis,true,ppt?7:5);
  if(!axis)return unavailable(uiText("Диапазон оси недоступен.","Axis range unavailable."),ch,esc);
  const horiz=ch.type==="hbar";
  const lg=legendBox(ch,showLegend?ser.map((s,i)=>({label:s.name||uiText("Ряд ","Series ")+(i+1),color:color(s.color)||palette[i%palette.length]})):[],W,H,top,0,esc);
  const xTitle=horiz?ch.axis?.title:ch.categoryAxis?.title,yTitle=horiz?ch.categoryAxis?.title:ch.axis?.title;
  const pl=(horiz?Math.min(135,Math.max(45,(W-lg.left-lg.right)*.42),14+Math.max(0,...cats.map(c=>String(c).length))*6.5):Math.max(41,tickWidth(axis,valueAxis,tickFont)+9))+(yTitle?17:0)+lg.left,pr=(horiz?Math.max(12,tickWidth(axis,valueAxis,tickFont)/2+5):12)+lg.right,pb=(horiz?24:34)+(xTitle?16:0)+lg.bottom,pt=top+lg.top;
  const iw=W-pl-pr,ih=H-pt-pb;
  if(iw<16||ih<16)return unavailable(uiText("Область построения слишком мала для подписей осей.","The plot area is too small for the axis labels."),ch,esc);
  /** @param {number} v */
  const vx=v=>pl+ratio(v,axis)*iw;
  /** @param {number} v */
  const vy=v=>pt+ih-ratio(v,axis)*ih;
  for(const v of axis.ticks){
    const stroke=gridStroke(valueAxis);
    if(stroke)g+=horiz?`<line x1="${vx(v)}" x2="${vx(v)}" y1="${pt}" y2="${pt+ih}"${stroke}/>`:`<line x1="${pl}" x2="${pl+iw}" y1="${vy(v)}" y2="${vy(v)}"${stroke}/>`;
    g+=horiz?`<text x="${vx(v)}" y="${pt+ih+14}" text-anchor="middle" font-size="${tickFont}" fill="#555">${esc(tickLabel(v,valueAxis))}</text>`:`<text x="${pl-6}" y="${vy(v)+3}" text-anchor="end" font-size="${tickFont}" fill="#555">${esc(tickLabel(v,valueAxis))}</text>`;
  }
  const slot=(horiz?ih:iw)/Math.max(1,n);
  const reversed=horiz&&["xlsx","pptx"].includes(ch.source||"")?!ch.categoryAxis?.reverse:!!ch.categoryAxis?.reverse;
  /** @param {number} i */
  const pos=i=>reversed?n-1-i:i;
  /** @param {number} i */
  const lab=i=>String(cats[i]??i+1);
  for(let i=0;i<n;i++){
    if(horiz){if(n<=40||i%Math.ceil(n/40)===0)g+=`<text x="${pl-6}" y="${pt+slot*(pos(i)+.5)+4}" text-anchor="end" font-size="${categoryFont}" fill="#333">${esc(shorten(lab(i),24))}</text>`;}
    else if(n<=40||i%Math.ceil(n/40)===0)g+=`<text x="${pl+slot*(pos(i)+.5)}" y="${pt+ih+14}" text-anchor="middle" font-size="${categoryFont}" fill="#333">${esc(shorten(lab(i),Math.max(3,Math.floor(slot/6))))}</text>`;
  }
  const bars=ser.filter(s=>["bar","hbar"].includes(s.kind||ch.type));
  const bw=slot*.8/(stacked?1:Math.max(1,bars.length)),baseline=Math.max(axis.lo,Math.min(axis.hi,0)),clip="office-plot-"+ ++chartId;
  g+=`<defs><clipPath id="${clip}"><rect x="${pl}" y="${pt}" width="${iw}" height="${ih}"/></clipPath></defs><g clip-path="url(#${clip})">`;
  ser.forEach((s,si)=>{
    const col=color(s.color)||palette[si%palette.length],kind=s.kind||ch.type;
    if(kind==="bar"||kind==="hbar"){
      const bi=stacked?0:bars.indexOf(s);
      s.vals.forEach((raw,i)=>{
        const v=num(raw);if(v==null)return;
        const segment=stack?.segments[si]?.[i];
        if(stacked&&!segment)return;
        const start=segment?.start??baseline,end=segment?.end??v,share=segment?.share;
        const fill=pointColor(s,i,col),tip=`${esc(s.name||"")} ${esc(lab(i))}: ${fmt(v,true)}${share!=null?` (${tickLabel(share,{format:"0.##%"})})`:""}`;
        const label=labelText(s.dataLabels||ch.dataLabels,lab(i),v,share);
        const attrs=segment?` class="dv-stack-segment" data-category="${i}" data-series="${si}" data-start="${start}" data-end="${end}"`:"";
        if(horiz){
          const y=pt+slot*pos(i)+slot*.1+bw*bi;
          g+=`<rect${attrs} x="${Math.min(vx(start),vx(end))}" y="${y}" width="${Math.abs(vx(end)-vx(start))}" height="${Math.max(bw*.66,bw-1)}" fill="${fill}"><title>${tip}</title></rect>`;
          if(label&&bw>=11&&(!stacked||Math.abs(vx(end)-vx(start))>=18)){
            const lx=stacked?(vx(start)+vx(end))/2:vx(end)+(end>=start?3:-3);
            g+=`<text x="${lx}" y="${y+bw/2+3}" text-anchor="${stacked?"middle":end>=start?"start":"end"}" font-size="9" fill="#222" stroke="#fff" stroke-width="1.5" paint-order="stroke">${esc(shorten(label,24))}</text>`;
          }
        }else{
          const x=pl+slot*pos(i)+slot*.1+bw*bi;
          g+=`<rect${attrs} x="${x}" y="${Math.min(vy(start),vy(end))}" width="${Math.max(bw*.66,bw-1)}" height="${Math.abs(vy(end)-vy(start))}" fill="${fill}"><title>${tip}</title></rect>`;
          if(label&&bw>=10&&(!stacked||Math.abs(vy(end)-vy(start))>=12)){
            const ly=stacked?(vy(start)+vy(end))/2+3:vy(end)+(end>=start?-4:11);
            g+=`<text x="${x+bw/2}" y="${ly}" text-anchor="middle" font-size="9" fill="#222" stroke="#fff" stroke-width="1.5" paint-order="stroke">${esc(shorten(label,24))}</text>`;
          }
        }
      });
    }else{
      /** @type {{x:number,y:number,value:number,i:number}[][]} */
      const segments=[];
      let segment=/** @type {{x:number,y:number,value:number,i:number}[]} */([]);
      for(let i=0;i<s.vals.length;i++){
        const v=num(s.vals[i]);
        if(v==null){if(segment.length)segments.push(segment);segment=[];}
        else segment.push({x:pl+slot*(pos(i)+.5),y:vy(v),value:v,i});
      }
      if(segment.length)segments.push(segment);
      for(const pts of segments){
        if(kind==="area")g+=`<path d="M${pts[0].x},${vy(baseline)} ${pts.map(p=>`L${p.x},${p.y}`).join(" ")} L${pts[pts.length-1].x},${vy(baseline)}Z" fill="${col}" opacity=".45"/>`;
        if(!s.lineHidden&&pts.length>1){
          const stroke=color(s.lineColor)||col;
          g+=s.smooth?`<path d="${smoothPath(pts)}" fill="none" stroke="${stroke}" stroke-width="2"/>`:`<polyline points="${pts.map(p=>`${p.x},${p.y}`).join(" ")}" fill="none" stroke="${stroke}" stroke-width="2"/>`;
        }
        for(const p of pts){
          g+=marker(s,p.i,p.x,p.y,col,`${esc(s.name||"")}: ${fmt(p.value,true)}`);
          const label=labelText(s.dataLabels||ch.dataLabels,lab(p.i),p.value);
          if(label)g+=`<text x="${p.x}" y="${p.y-7}" text-anchor="middle" fill="#222" font-size="9" stroke="#fff" stroke-width="1.5" paint-order="stroke">${esc(shorten(label,24))}</text>`;
        }
      }
    }
  });
  g+="</g>";
  g+=horiz?`<line x1="${vx(baseline)}" x2="${vx(baseline)}" y1="${pt}" y2="${pt+ih}" stroke="#888"/>`:`<line x1="${pl}" x2="${pl+iw}" y1="${vy(baseline)}" y2="${vy(baseline)}" stroke="#888"/>`;
  g+=axisTitle(xTitle,pl+iw/2,pt+ih+30,false,iw,esc)+axisTitle(yTitle,lg.left+12,pt+ih/2,true,ih,esc)+lg.html;
  return svg(W,H,title+g);
}

/** Translate authored UI text only. Standalone module consumers default to Russian.
 * @param {string} ru @param {string} en */
function uiText(ru,en){return typeof PVI18n==="undefined"?ru:PVI18n.t(ru,en);}
