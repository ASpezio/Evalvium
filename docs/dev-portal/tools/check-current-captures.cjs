/* Verify genuine current captures and opt-in historical recordings on actual Pages markup. */
'use strict';
const A=require('node:assert/strict'),http=require('node:http'),path=require('node:path'),fs=require('node:fs'),{once}=require('node:events'),{chromium}=require('playwright');
const dir=path.resolve(__dirname,'../site'),source=path.resolve(__dirname,'../../screenshots');
const media=path.join(dir,'assets/media'),types={'.html':'text/html;charset=utf-8','.css':'text/css','.js':'application/javascript','.png':'image/png','.webp':'image/webp','.gif':'image/gif','.webm':'video/webm','.woff2':'font/woff2','.woff':'font/woff','.svg':'image/svg+xml'};
(async()=> {
 const files=fs.readdirSync(source).filter(n=>/\.(png|webp)$/.test(n));
 const posters=fs.readdirSync(path.resolve(__dirname,'../assets/media')).filter(n=>/\.webp$/.test(n));
 for(const name of files) A.deepEqual(fs.readFileSync(path.join(source,name)),fs.readFileSync(path.join(media,name)),name+' stale or substituted');
 for(const name of posters) A.deepEqual(fs.readFileSync(path.resolve(__dirname,'../assets/media',name)),fs.readFileSync(path.join(media,name)),name+' stale or substituted');
 A.ok(files.length>=69); A.equal(posters.length,10);
 const srv=http.createServer((req,res)=>{const u=decodeURIComponent(new URL(req.url,'http://localhost').pathname);const prefix='/Evalvium/';const p=path.resolve(dir,u===prefix?'index.html':u.slice(prefix.length));if(!u.startsWith(prefix)||!p.startsWith(dir+path.sep)||!fs.existsSync(p)||!fs.statSync(p).isFile()){res.statusCode=404;return res.end()}res.setHeader('content-type',types[path.extname(p)]||'application/octet-stream');fs.createReadStream(p).pipe(res)});
 srv.listen(0,'127.0.0.1');await once(srv,'listening');const base='http://127.0.0.1:'+srv.address().port+'/Evalvium/';
 const b=await chromium.launch();let inspected=0,photos=0,archives=0;
 try {
  for(const [width,height] of [[320,780],[390,844],[1440,960]]){
   const p=await b.newPage({viewport:{width,height},reducedMotion:'reduce'}),errors=[];
   p.on('pageerror',e=>errors.push(String(e)));await p.route('**/*',r=>r.request().url().startsWith(base)?r.continue():r.abort());
   for(const theme of ['light','dark']){
    await p.addInitScript(t=>localStorage.setItem('proverka-book-theme',t),theme);
    for(const name of fs.readdirSync(dir).filter(n=>n.endsWith('.html'))){
     await p.goto(base+name,{waitUntil:'domcontentloaded'});await p.evaluate(()=>document.fonts.ready);await p.evaluate(t=>document.documentElement.dataset.theme=t,theme);
     const m=await p.evaluate(async()=>{
      const map=window.PV_CAPTURE_SIZES||{},bad=[];let photos=0,archives=0;
      for(const img of [...document.images]){if(!img.src)continue;const name=new URL(img.src,document.baseURI).pathname.split('/').pop();if(/\.gif$/i.test(name))bad.push('Historical GIF in image: '+name);if(!map[name])continue;let [w,h]=map[name];if(img.complete&&img.naturalWidth&&(img.naturalWidth!==w||img.naturalHeight!==h))bad.push('Natural dimension: '+name);const dims=[img.getAttribute('width'),img.getAttribute('height')];if(dims.every(Boolean)&&(+dims[0]!==w||+dims[1]!==h))bad.push('declared dimension: '+name);photos++}
      for(const video of document.querySelectorAll('video')){const d=video.closest('details.archive-video');if(!d||d.open||!d.querySelector('summary').textContent.includes('Архив'))bad.push('unmarked/open old video');if(!video.paused||video.autoplay||video.getAttribute('preload')!=='none')bad.push('autoplay/preload old video');archives++}
      return {bad,photos,archives,overflow:document.documentElement.scrollWidth>innerWidth};
     });A.deepEqual(m.bad,[],`${name}/${theme}/${width}`);A.equal(m.overflow,false,`overflow ${name}/${theme}/${width}`);photos+=m.photos;archives+=m.archives;inspected++; if(process.env.PV_QA_TRACE)console.log(width,theme,name,m.photos,m.archives);
    }
   }
   await p.goto(base,{waitUntil:'domcontentloaded'});await p.emulateMedia({reducedMotion:'no-preference'});const d=p.locator('details.archive-video:visible').first();await d.locator('summary').scrollIntoViewIfNeeded();await p.waitForTimeout(4600);A.equal(await d.evaluate(x=>x.open),false);A.equal(await d.locator('video').evaluate(v=>v.paused),true);await d.locator('summary').focus();await p.keyboard.press('Enter');await p.waitForTimeout(850);A.equal(await d.evaluate(x=>x.open),true);A.equal(await d.locator('video').evaluate(v=>v.paused),true);await d.locator('summary').focus();await p.keyboard.press('Enter');await p.waitForTimeout(850);A.equal(await d.evaluate(x=>x.open),false);
   A.deepEqual(errors,[]);await p.close();
  }
  console.log(`PASS ${files.length} genuine screenshot files + ${posters.length} genuine posters (byte-identical), ${inspected} page/theme/width states, ${photos} verified photo placements, ${archives} archived paused recordings, keyboard opt-in and no automatic start`);
 } finally {await b.close();srv.close()}
})().catch(err=>{console.error(err);process.exitCode=1});
