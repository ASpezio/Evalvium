/* Local verification of the Evalvium skin on real built pages. No network, no app profiles. */
"use strict";
const A=require("node:assert/strict"),fs=require("node:fs"),http=require("node:http"),path=require("node:path"),{once}=require("node:events"),{chromium}=require("playwright");
const dir=path.resolve(__dirname,"../site"),prefix="/Evalvium/";
const mime={".html":"text/html;charset=utf-8",".css":"text/css",".js":"application/javascript",".svg":"image/svg+xml",".png":"image/png",".webp":"image/webp",".woff":"font/woff",".woff2":"font/woff2",".webm":"video/webm",".gif":"image/gif"};
(async()=>{
 const source=path.resolve(__dirname,"../../../ui/brand");
 for(const [a,b] of [["full.svg","mark.svg"],["checking.svg","precision-checking.svg"],["journal.svg","precision-journal.svg"],["mark.svg","precision-logo.svg"],["mark-inverse.svg","precision-logo-inverse.svg"]]){
   A.deepEqual(fs.readFileSync(path.join(source,a)),fs.readFileSync(path.join(dir,"assets",b)), "Brand vector drift: "+b);
 }
 const srv=http.createServer((req,res)=>{const u=decodeURIComponent(new URL(req.url,"http://localhost").pathname);const p=path.resolve(dir,u===prefix?"index.html":u.slice(prefix.length));if(!u.startsWith(prefix)||!p.startsWith(dir+path.sep)||!fs.existsSync(p)||!fs.statSync(p).isFile()){res.statusCode=404;return res.end()}res.setHeader("Content-Type",mime[path.extname(p)]||"application/octet-stream");fs.createReadStream(p).pipe(res);});
 srv.listen(0,"127.0.0.1");await once(srv,"listening");const base="http://127.0.0.1:"+srv.address().port+prefix;
 const b=await chromium.launch();
 try{
  for(const [w,h] of [[320,780],[390,844],[768,1000],[1440,900]]){
   const page=await b.newPage({viewport:{width:w,height:h},reducedMotion:"reduce",colorScheme:"dark"});
   const errors=[];page.on("pageerror",e=>errors.push(String(e)));await page.route("**/*",route=>route.request().url().startsWith(base)?route.continue():route.abort());
   await page.goto(base);await page.locator("h1").waitFor();await page.evaluate(()=>document.fonts.ready);
   for(const theme of ["light","dark"]){
    await page.evaluate(t=>{localStorage.setItem("proverka-book-theme",t);document.documentElement.dataset.theme=t},theme);
    for(const entry of ["index.html","checking.html","journal.html","handbook.html","search.html"]){
     await page.goto(base+entry);await page.evaluate(()=>document.fonts.ready);
     A.match(await page.title(),/Evalvium/);A.equal(await page.locator(".mast .brand strong").innerText(),"Evalvium");
     const metrics=await page.evaluate(()=>{
       const root=document.documentElement,body=getComputedStyle(document.body),contrast=(a,b)=>{function lp(c){let [r,g,b]=c.match(/\d+/g).slice(0,3).map(n=>Number(n)/255).map(v=>v<=.04045?v/12.92:((v+.055)/1.055)**2.4);return .2126*r+.7152*g+.0722*b};let l=lp(a),m=lp(b);return (Math.max(l,m)+.05)/(Math.min(l,m)+.05);};
       const mast=document.querySelector(".mast"),brand=document.querySelector(".mast .brand strong"),nav=document.querySelector(".mast-index-link");
       const text=brand.getBoundingClientRect(),link=nav.getBoundingClientRect(),style=getComputedStyle(brand),ms=getComputedStyle(mast);
       return {v:innerWidth,doc:root.scrollWidth,theme:root.dataset.theme,body:body.backgroundColor,bodyContrast:contrast(body.color,body.backgroundColor),brandContrast:contrast(style.color,ms.backgroundColor),overlap:link.width>0&&Math.min(text.right,link.right)-Math.max(text.left,link.left)>1&&Math.min(text.bottom,link.bottom)-Math.max(text.top,link.top)>1};
     });
     A.equal(metrics.theme,theme,entry);A.ok(metrics.doc<=w+1,JSON.stringify({entry,w,theme,metrics}));A.ok(metrics.bodyContrast>=4.5&&metrics.brandContrast>=4.5,JSON.stringify(metrics));A.ok(!metrics.overlap,JSON.stringify(metrics));
     if(process.env.PRECISION_SHOTS&&(w===390||w===1440)&&["index.html","checking.html","search.html"].includes(entry)){fs.mkdirSync(process.env.PRECISION_SHOTS,{recursive:true});await page.screenshot({path:path.join(process.env.PRECISION_SHOTS,w+"-"+theme+"-"+entry.replace(".html",".png"))});}
    }
    await page.goto(base);
    // Browser theme preference/keyboard path is exercised through the actual button.
    await page.locator(".theme-toggle").focus();A.equal(await page.locator(".theme-toggle").evaluate(el=>el===document.activeElement),true);
    await page.keyboard.press("Enter");A.equal(await page.evaluate(()=>document.documentElement.dataset.theme),theme==="light"?"dark":"light");
    await page.keyboard.press("Enter");A.equal(await page.evaluate(()=>document.documentElement.dataset.theme),theme);
    // Native buttons for the preserved carousel, keyboard-only, and real enlarged source.
    await page.locator('#spatial-a [data-spatial="2"]').focus();await page.keyboard.press("Enter");
    A.equal(await page.locator("#spatial-a .spatial-console").getAttribute("data-active"),"2");
    await page.locator("#spatial-a .spatial-enlarge").focus();
    A.equal(await page.locator("#spatial-a .spatial-enlarge").getAttribute("href"),"assets/media/evalvium-precision-journal.png");
    A.equal(await page.locator("#precision-captures img").count(),4);
    if(w===390||w===1440){
     const first=page.locator("#precision-captures a").first();await first.scrollIntoViewIfNeeded();
     await first.locator("img").evaluate(i=>{i.loading="eager";return i.decode()});
     A.deepEqual(await first.locator("img").evaluate(i=>[i.naturalWidth,i.naturalHeight]),[1440,960]);
     await first.focus();await page.keyboard.press("Enter");
     const glass=page.locator("#shot-glass[open]");await glass.waitFor();await page.keyboard.press("Escape");await glass.waitFor({state:"hidden"});
     A.equal(await first.evaluate(e=>document.activeElement===e),true);
    }
    // Open the matching documentation through the new edition link.
    await page.locator('.precision-editions a[href="journal.html"]').focus();await page.keyboard.press("Enter");await page.waitForURL(/journal\.html$/);A.match(page.url(),/journal\.html$/);
    A.equal(await page.evaluate(()=>document.documentElement.dataset.theme),theme);
   }
   A.deepEqual(errors,[]);await page.close();
  }
  console.log("Precision: 4 viewports × 2 explicit themes × 5 genuine pages; document width, contrast, keyboard theme/case navigation, persistence and no page errors verified.");
 }finally{await b.close();srv.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
