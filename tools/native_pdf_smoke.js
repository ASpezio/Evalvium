"use strict";
// Offline real app/worker proof; never invokes an AI provider. A fixture PDF
// with embedded Cyrillic font, graphics and two pages is generated at runtime.
const assert=require("node:assert/strict"),fs=require("node:fs"),path=require("node:path"),os=require("node:os"),{spawnSync}=require("node:child_process");
const servers=require("./audit_smoke_server")();
const PY=process.env.PYTHON||"python3";
function python(source,args){const p=spawnSync(PY,["-c",source,...args],{encoding:"utf8"});assert.equal(p.status,0,p.stderr||String(p.error));return p.stdout;}
(async()=>{
 const dir=fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-native-pdf-"));let browser;
 const fixture=path.join(dir,"Synthetic native PDF.pdf");
 try{
  python(`import sys\nfrom reportlab.pdfgen import canvas\nfrom reportlab.pdfbase import pdfmetrics\nfrom reportlab.pdfbase.ttfonts import TTFont\npdfmetrics.registerFont(TTFont('FixtureSans','/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf'))\nc=canvas.Canvas(sys.argv[1],pagesize=(400,300)); c.setFont('FixtureSans',18);c.drawString(20,250,'Учебный пример: 12 × 34');c.setFillColorRGB(0.5,0.2,0.9);c.rect(20,30,120,40,fill=1);c.showPage();c.setFont('Helvetica',12);c.drawString(30,220,'Second synthetic page.');c.showPage();c.save()`,[fixture]);
  const b64=fs.readFileSync(fixture).toString("base64");const {api,base}=await servers.server(path.join(dir,"profile"));
  if(process.env.STAGED_PDFIUM_DIR){
   const bundle=path.join(path.dirname(servers.app),"pdfium-runtime");assert.ok(!fs.existsSync(bundle),"Expected an initially unstaged app");
   let s=await api("pdf_native_status",{});assert.equal(s.available,false);await assert.rejects(api("pdf_native_text",{b64}));
   const view=await api("doc_view",{path:fixture});assert.equal(view.kind,"pdf");assert.ok(view.b64);
   const pending=(await api("add_paths",{kind:"works",paths:[fixture],group:"Synthetic PDF QA",free_check:true})).added_ids[0];assert.ok(pending);await assert.rejects(api("pdf_native_prepare",{id:pending}));await assert.rejects(api("set_pdf_text",{id:pending,text:"Legacy frontend value"}));assert.equal((await api("state")).works.find(w=>w.id===pending).needs_pdf,true);
   // The package installer creates the directory from exact wheel input. The
   // test only copies the already staged and independently checked candidate.
   fs.cpSync(process.env.STAGED_PDFIUM_DIR,bundle,{recursive:true,errorOnExist:true,force:false});
  }
  const s=await api("pdf_native_status",{});assert.equal(s.available,true,JSON.stringify(s));const notice=await api("pdf_native_notices",{});assert.ok(notice.text.length>10000&&/freetype/i.test(notice.text));
  const r=await api("pdf_native_text",{b64});assert.equal(r.backend,"pdfium-8216-confined");assert.equal(r.page_count,2);assert.equal(r.pages[0].text,"Учебный пример: 12 × 34");assert.equal(r.pages[1].text,"Second synthetic page.");assert.ok(r.pages[0].font_samples.some(f=>f.pt===18&&f.chars>10));assert.equal(r.pages[0].visual,true);assert.equal(r.pages[1].visual,false);
  const im=await api("pdf_native_page",{b64,page:1});assert.equal(im.backend,"pdfium-8216-confined");assert.equal(im.mime,"image/png");assert.equal(im.width,800);assert.equal(im.height,600);
  const img=path.join(dir,"render.png");fs.writeFileSync(img,Buffer.from(im.b64,"base64"));
  python(`from PIL import Image\nimport sys\nim=Image.open(sys.argv[1]);assert im.size==(800,600);assert sum(1 for r,g,b in im.convert('RGB').getdata() if r>90 and g<100 and b>150)>4000;assert sum(1 for r,g,b in im.convert('RGB').getdata() if max(r,g,b)<160)>1000`,[img]);
  await assert.rejects(api("pdf_native_page",{b64,page:3}));
  if(process.env.CHROMIUM){const {chromium}=require("playwright");browser=await chromium.launch({executablePath:process.env.CHROMIUM,args:["--no-sandbox","--disable-dev-shm-usage"]});const page=await browser.newPage({viewport:{width:1250,height:850}});await page.route("**/*",route=>route.request().url().startsWith(base+"/")?route.continue():route.abort());await page.goto(base);await page.waitForSelector("#app .page-head");const id=await page.evaluate(async path=>{S.state=await api("add_paths",{kind:"works",paths:[path],group:"Synthetic PDF QA",free_check:true});return S.state.added_ids?.[0]||S.state.works.find(w=>w.path===path)?.id;},fixture);assert.ok(id);await page.evaluate(async id=>{S.state=await api("state");await prepareFiles([id]);},id);let state=await api("state");const work=state.works.find(w=>w.id===id);assert.ok(work);assert.equal(work.needs_pdf,false);const details=await api("work",{id});assert.ok(JSON.stringify(details).includes("Учебный пример"));console.log("Native PDF grading data prepared in actual browser UI; no external model called.");}
  console.log("PASS: native PDFium actual app API, Cyrillic text, second page, font 18pt, real PNG geometry, invalid page denied; no unisolated extraction.");
 }finally{if(browser)await browser.close();await servers.close();fs.rmSync(dir,{recursive:true,force:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
