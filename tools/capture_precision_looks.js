"use strict";
// Real Evalvium screenshots from disposable synthetic profiles. The only image
// processing is lossless WebP encoding and a scroll-stitch of the actual style
// selection panel (no UI element is painted, invented, or rearranged).
const fs=require("node:fs"),os=require("node:os"),path=require("node:path"),assert=require("node:assert/strict");
const {execFileSync}=require("node:child_process"),{chromium}=require("playwright"),pool=require("./audit_smoke_server")();
const temp=fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-looks-capture-"));
const output=path.resolve(process.argv[2]||"docs/screenshots");
const metadata=path.resolve(process.argv[3]||path.join(output,"capture-looks-metadata.json"));
const styleIds=["precision","notebook","liquid","glass","fluent","swiss","soft","brutal","news","terminal","neon","archive","orbit","draft"];
const frames={};
const png=(name)=>path.join(temp,name+".png");
function webp(src,dest){
  execFileSync("python3",["-c","from PIL import Image; import sys; Image.open(sys.argv[1]).convert('RGB').save(sys.argv[2], 'WEBP', lossless=True, method=5)",src,path.join(output,dest)]);
}
function size(file){return JSON.parse(execFileSync("python3",["-c","import json,sys; from PIL import Image; print(json.dumps(Image.open(sys.argv[1]).size))",file],{encoding:"utf8"}));}
function stitch(sources,width,height,dest) {
  execFileSync("python3",["-c",`import json,sys
from PIL import Image
spec=json.loads(sys.argv[1])
im=Image.new("RGB",(spec["width"],spec["height"]))
for part in spec["sources"]:
    crop=Image.open(part["path"]).convert("RGB")
    im.paste(crop,(0,part["offset"]))
im.save(spec["dest"],"WEBP",lossless=True,method=5)`,JSON.stringify({sources,width,height,dest:path.join(output,dest)})]);
}
(async()=>{
  let browser;const errors=[];
  try {
    fs.mkdirSync(output,{recursive:true});
    browser=await chromium.launch({executablePath:process.env.CHROMIUM||process.env.PV_CHROMIUM||undefined,args:["--no-sandbox"]});
    const {base,api}=await pool.server(path.join(temp,"profile"));
    const nativeManifest=fs.readFileSync(path.resolve(__dirname,"../src-tauri/Cargo.toml"),"utf8");
    const expectedVersion=/^version\s*=\s*"([^"]+)"/m.exec(nativeManifest)?.[1];
    assert.ok(expectedVersion,"App manifest version is missing");
    assert.equal((await api("app_info")).version,expectedVersion,"Build the current app version before capturing screenshots");
    frames.version=expectedVersion;
    frames.engineSha256=require("node:crypto").createHash("sha256").update(fs.readFileSync(pool.app)).digest("hex");
    const group="УЧ-01",names=["Студент 01","Студент 02","Студент 03","Студент 04"];
    await api("set_settings",{settings:{onboarded:true,look_style:"precision",theme:"precision-light",font_ui:"Golos Text",font_head:"Golos Text",font_size:14.5,ui_language:"ru",sound:false,animations:false,updates:{mode:"manual"}}});
    await api("group_save",{name:group,program:"СПО-9"});
    await api("journal_roster",{group,names});
    for(let i=1;i<=3;i++){
      const code="ПР"+i;
      await api("journal_topic",{group,code,topic:{kind:"work",issued:"2026-09-10",subject:"Информатика"}});
      for(let n=0;n<names.length;n++)if((n+i)%5!==0)await api("journal_set",{group,student:names[n],code,grade:[5,4,4.5,3][(i+n)%4],comment:"Учебный пример"});
    }
    const page=await browser.newPage({viewport:{width:1480,height:1040},deviceScaleFactor:1,reducedMotion:"reduce",colorScheme:"light"});
    page.setDefaultTimeout(15000);
    page.on("pageerror",error=>errors.push(String(error)));
    await page.route("**/*",route=>new URL(route.request().url()).origin===base?route.continue():route.abort());
    const ready=async()=>{
      await page.evaluate(()=>document.fonts.ready);
      await page.locator("#splash").waitFor({state:"detached"});
      await page.locator("#appVer").filter({hasText:expectedVersion}).waitFor({state:"attached"});
    };
    const nav=async()=>{await page.locator('.step[data-view="journal"]').click();await page.locator("#jBody .journal-wrap").waitFor();await ready();};
    const closeLook=async()=>{await page.locator("#lkClose").click();await page.locator(".look-modal").waitFor({state:"detached"});};
    const openLook=async()=>{await page.locator("#lookBtn").click();await page.locator(".look-modal").waitFor();await ready();};
    const goFresh=async()=>{await page.goto(base);await page.locator("#view .page-head").waitFor();await nav();};
    const rect=async(sel)=>page.locator(sel).evaluate(el=>{const r=el.getBoundingClientRect();return [Math.floor(r.x),Math.floor(r.y),Math.ceil(r.right),Math.ceil(r.bottom)]});
    const box=(r,x=0,y=0)=>[r[0]-x,r[1]-y,r[2]-r[0],r[3]-r[1]];
    const clearFocus=()=>page.evaluate(()=>{if(document.activeElement instanceof HTMLElement)document.activeElement.blur();});
    const screenshot=async(filepath,clip)=>{await clearFocus();await ready();await page.screenshot({path:filepath,animations:"disabled",...(clip?{clip}:{})});};
    const full=(name)=>screenshot(path.join(output,name));
    await goFresh();

    // Regular viewport, current built-in appearance selector.
    await openLook();
    await full("look.png");
    frames.look={w:1480,h:1040,close:box(await rect("#lkClose"))};
    // Atlas: keep the actual full modal header and scroll the body until all 14
    // style cards have been captured. Stitched rows come from the live viewport.
    const modal=await rect(".look-modal"),body=await rect(".look-modal .modal-body");
    const cards=await page.locator(".look-modal .st-grid").first().locator("[data-st]").evaluateAll(els=>els.map(el=>{const r=el.getBoundingClientRect();return [el.dataset.st,Math.floor(r.x),Math.floor(r.y),Math.ceil(r.right),Math.ceil(r.bottom)];}));
    assert.deepEqual(cards.map(c=>c[0]),styleIds);
    const width=modal[2]-modal[0],targetBottom=Math.max(...cards.map(c=>c[4]))+10;
    const sources=[]; let current=Math.min(body[3]-18,targetBottom);
    const capturePart=async(y,h,offset,n)=>{if(h<=0)return;const p=png("look-atlas-"+n);await screenshot(p,{x:modal[0],y,width,height:h});sources.push({path:p,offset});};
    await capturePart(modal[1],current-modal[1],0,0);
    let i=1;
    while(current<targetBottom){
      const offset=current-body[1];
      const scrollTop=await page.locator(".look-modal .modal-body").evaluate((el,n)=>{el.scrollTop=n;return Math.round(el.scrollTop);},offset);
      const currentVisibleY=body[1]+offset-scrollTop;
      assert.ok(currentVisibleY>=body[1]&&currentVisibleY<body[3],JSON.stringify({current,offset,scrollTop,currentVisibleY,body}));
      const h=Math.min(body[3]-18-currentVisibleY,targetBottom-current);
      assert.ok(h>0);
      await capturePart(currentVisibleY,h,current-modal[1],i++);
      current+=h;
    }
    stitch(sources,width,targetBottom-modal[1],"styles-gallery.webp");
    frames.gallery={w:width,h:targetBottom-modal[1],close:box(await rect("#lkClose"),modal[0],modal[1]),cards:cards.map(c=>[c[0],c[1]-modal[0],c[2]-modal[1],c[3]-c[1],c[4]-c[2]])};
    await closeLook();

    // Current settings panel in the normal desktop window, including expanded
    // performance controls and loaded local-only status information.
    const openSettings=async()=>{
      await page.locator("#setBtn").click();await page.locator("#sSectionJump").waitFor();
      await page.locator("#sVault").filter({hasNotText:"Загрузка…"}).waitFor();
      const p=page.locator("#pfMore");if(await p.count()&&!await p.evaluate(el=>el.open))await p.locator("summary").click();
      await page.locator("#drawerBody").evaluate(el=>{el.scrollTop=0;});
      await ready();
      const text=await page.locator("#drawerBody").innerText();
      assert.match(await page.locator("#sAbout").innerText(),new RegExp("Evalvium[\\s\\S]*"+expectedVersion.replaceAll(".","\\.")));
      assert.doesNotMatch(text,/Проверка заданий|Проверки заданий|Assignment Checking|\.proverka\b/iu);
    };
    const closeSettings=async()=>{await page.locator("#drawerClose").click();await page.locator("#drawer.on").waitFor({state:"detached"});};
    await openSettings();
    await full("settings.png");
    frames.settings={w:1480,h:1040,close:box(await rect("#drawerClose"))};
    // For the entire settings panel, enlarge only the OS/browser viewport.
    // The drawer itself is not altered; a tall window lets all sections render
    // as one real capture. This includes the language and AI/review sections.
    for(const [key,windowWidth] of [["wide",1480],["phone",760]]){
      await page.setViewportSize({width:windowWidth,height:1040});
      let bodyHeight=await page.locator("#drawerBody").evaluate(el=>el.scrollHeight);
      for(let n=0;n<4;n++){
        await page.setViewportSize({width:windowWidth,height:bodyHeight+24});
        await ready();await page.locator("#drawerBody").evaluate(el=>{el.scrollTop=0;});
        const d=await page.locator("#drawerBody").evaluate(el=>({full:el.scrollHeight,visible:el.clientHeight}));
        if(d.full<=d.visible+1)break;
        bodyHeight=d.full;
      }
      const d=await page.locator("#drawerBody").evaluate(el=>({full:el.scrollHeight,visible:el.clientHeight}));
      assert.ok(d.full<=d.visible+1,JSON.stringify({key,...d}));
      const drawer=await rect("#drawer"),crop=box(drawer);
      const anchors=await page.locator("#drawerBody").evaluate(el=>[...el.children].filter(n=>n.classList.contains("set-sec")).map(n=>n.querySelector("h3")||n.querySelector("label b")).filter(Boolean).map(n=>[n.textContent.trim(),Math.floor(n.getBoundingClientRect().top)]));
      await screenshot(png("settings-"+key),{x:crop[0],y:crop[1],width:crop[2],height:crop[3]});
      webp(png("settings-"+key),"settings-"+key+".webp");
      frames[key]={w:crop[2],h:crop[3],close:box(await rect("#drawerClose"),crop[0],crop[1]),x:crop[0],y:crop[1],anchors:anchors.map(a=>[a[0],a[1]-crop[1]])};
    }
    await page.setViewportSize({width:1480,height:1040});await closeSettings();

    // Capture the real setup dialog from a fresh onboarding state. The browser
    // harness exposes the same entry point as first-time native startup.
    await api("set_settings",{settings:{onboarded:false}});
    await page.goto(base+"/?firstrun=1");await page.locator(".fr-overlay.on .modal").waitFor();await ready();
    const fr=await rect(".fr-overlay.on .modal"),frBox=box(fr);
    await screenshot(path.join(output,"first-run-dialog.png"),{x:frBox[0],y:frBox[1],width:frBox[2],height:frBox[3]});
    frames.firstRun={w:frBox[2],h:frBox[3]};
    await api("set_settings",{settings:{onboarded:true}});

    // Every style is explicitly selected in the real Appearance window, then
    // captured on the same synthetic journal. Legacy layouts retain their own
    // recommended palettes and fonts; no screenshots are recoloured.
    await page.setViewportSize({width:1480,height:1040});
    frames.styles={w:1480,h:1040,ids:styleIds};
    for(const id of styleIds){
      await api("set_settings",{settings:{look_style:"notebook",theme:"paper",font_ui:"Inter",font_head:"Lora"}});
      await goFresh();await openLook();
      const button=page.locator('.look-modal [data-st="'+id+'"]');
      await button.click();
      await page.waitForFunction(id=>settings().look_style===id,id);
      await page.locator('#app[data-style="'+id+'"]').waitFor();
      await closeLook();await ready();
      // Capture a normal desktop-size full view, preserving the page heading.
      await page.locator("#view").evaluate(el=>{el.scrollTop=0;});
      await screenshot(png("style-"+id));
      webp(png("style-"+id),"style-"+id+".webp");
      console.log("captured",id);
    }
    assert.deepEqual(errors,[]);
    for(const file of ["first-run-dialog.png","look.png","settings.png","settings-wide.webp","settings-phone.webp","styles-gallery.webp",...styleIds.map(id=>"style-"+id+".webp")]){
      const info=size(path.join(output,file));assert.ok(info[0]>0&&info[1]>0);
    }
    fs.mkdirSync(path.dirname(metadata),{recursive:true});fs.writeFileSync(metadata,JSON.stringify(frames,null,2)+"\n");
    console.log("OK — twenty real screenshot assets; capture metadata at "+metadata);
  }finally{if(browser)await browser.close();await pool.close();fs.rmSync(temp,{recursive:true,force:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
