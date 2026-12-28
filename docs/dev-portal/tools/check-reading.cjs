/* Exercise the published route, not a component stub. No network dependencies. */
'use strict';
const fs = require('node:fs'), path = require('node:path'), http = require('node:http');
const {once} = require('node:events'), A = require('node:assert/strict');
const {chromium} = require('playwright');
const dir = path.resolve(__dirname, '../site'), prefix = '/Evalvium/';
const mime = {'.html':'text/html;charset=utf-8','.css':'text/css','.js':'application/javascript','.svg':'image/svg+xml','.png':'image/png','.woff2':'font/woff2','.webp':'image/webp'};
(async () => {
  const server = http.createServer((req,res) => {
    const name = new URL(req.url,'http://localhost').pathname;
    const file = path.resolve(dir, name === prefix ? 'index.html' : name.slice(prefix.length));
    if (!name.startsWith(prefix) || !file.startsWith(dir+path.sep) || !fs.existsSync(file) || !fs.statSync(file).isFile()) {
      res.writeHead(404); res.end(); return;
    }
    res.setHeader('content-type', mime[path.extname(file)] || 'application/octet-stream');
    fs.createReadStream(file).on('error',()=>res.destroy()).pipe(res);
  });
  server.listen(0,'127.0.0.1'); await once(server,'listening');
  const base = 'http://127.0.0.1:'+server.address().port+prefix;
  let b;
  try {
    b = await chromium.launch();
    const p = await b.newPage({colorScheme:'dark',reducedMotion:'reduce'});
    for (const w of [320,390,768,1440,1920,2560]) {
      await p.setViewportSize({width:w,height:920});
      await p.goto(base+'#ask-ai'); await p.evaluate(()=>document.fonts.ready);
      const m = await p.evaluate(() => {
        const get=q=>document.querySelector(q), r=q=>get(q).getBoundingClientRect();
        const body=get('.ask-case-notes p:not(.ask-lead)'), shot=r('.ask-case-figure img');
        return {font:parseFloat(getComputedStyle(body).fontSize), caption:parseFloat(getComputedStyle(get('.ask-case-figure figcaption')).fontSize),
          gap:shot.left-body.getBoundingClientRect().right, photo:shot.width, overflow:document.documentElement.scrollWidth-document.documentElement.clientWidth,
          dark:getComputedStyle(document.body).backgroundColor};
      });
      A.ok(m.overflow<=1 && m.font>=16 && m.caption>=15,JSON.stringify({w,m}));
      A.equal(m.dark,'rgb(17, 23, 34)','Respect the system dark scheme on the home page');
      if(w>=1920)A.ok(m.gap>=12 && m.gap<=84 && m.photo<=960 && m.font>=18,JSON.stringify({w,m}));
    }
    const shot = p.locator('.ask-case-figure a');
    await shot.focus(); await p.keyboard.press('Enter'); await p.locator('#shot-glass[open]').waitFor();
    await p.keyboard.press('Escape'); await p.locator('#shot-glass').waitFor({state:'hidden'});
    A.ok(await shot.evaluate(e=>document.activeElement===e));
    await p.keyboard.press('/'); A.equal(await p.locator('#find[open]').count(),0);
    await p.keyboard.press('Control+k'); await p.locator('#find[open]').waitFor(); await p.keyboard.press('Escape');
    await p.emulateMedia({forcedColors:'active'}); await p.locator('.ask-chapter').focus();
    A.equal(await p.locator('.ask-chapter').evaluate(e=>getComputedStyle(e).outlineStyle),'solid');
    await p.emulateMedia({forcedColors:'none'});
    // Real browser default font preference, not CSS zoom or an injected stylesheet.
    const cdp=await p.context().newCDPSession(p);
    await cdp.send('Page.setFontSizes',{fontSizes:{standard:32}});
    for(const width of [320,960,1280]){
    await p.setViewportSize({width,height:920});
    for(const f of fs.readdirSync(dir).filter(n=>n.endsWith('.html'))){
      await p.goto(base+f,{waitUntil:'domcontentloaded'}); await p.evaluate(()=>document.fonts.ready);
      const m=await p.evaluate(()=>[getComputedStyle(document.documentElement).fontSize,document.documentElement.scrollWidth-document.documentElement.clientWidth]);
      A.equal(m[0],'32px',f); A.ok(m[1]<=1,f+' overflows at 200% default type by '+m[1]+'px');
    }
    }
    console.log('Reading: 6 widths, system dark, wide composition, keyboard zoom/search, forced-colors focus, and double-size browser type on all 9 pages passed.');
  }finally{if(b)await b.close();server.close()}
})().catch(err=>{console.error(err);process.exitCode=1});
