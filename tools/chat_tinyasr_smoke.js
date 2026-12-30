"use strict";
// Действительные кнопки, фальшивый вход Chromium, Web Audio и нативный Rust декодер.
// Только тестовый IPC (не WebView2); ни разрешений реального устройства, ни внешних запросов.
const {chromium}=require("playwright"), assert=require("node:assert/strict"), http=require("node:http");
const fs=require("node:fs/promises"), os=require("node:os"), path=require("node:path"), {execFile}=require("node:child_process");
const exec=require("node:util").promisify(execFile);
(async()=>{
 const [bin,models,wav]=process.argv.slice(2,5).map(p=>path.resolve(p)),lang=process.argv[5]||"en";assert.ok(["ru","en"].includes(lang));if(!wav)throw Error("chat_tinyasr_smoke <offline_smoke> <models-dir> <synthetic speech.wav> [en|ru]");
 const base=path.resolve(__dirname,"../ui"),tmp=await fs.mkdtemp(path.join(os.tmpdir(),"tinyasr-fixture-"));
 const server=http.createServer(async(req,res)=>{try{
  const f=path.resolve(base,"."+new URL(req.url,"http://localhost").pathname);if(!f.startsWith(base+path.sep))throw Error();
  res.setHeader("Content-Type",({".html":"text/html; charset=utf-8",".css":"text/css",".js":"text/javascript"})[path.extname(f)]||"application/octet-stream");res.end(await fs.readFile(f));
 }catch{res.writeHead(404).end();}});
 await new Promise(r=>server.listen(0,"127.0.0.1",r));let browser;
 try{
  browser=await chromium.launch({args:["--use-fake-device-for-media-stream","--use-fake-ui-for-media-stream","--use-file-for-fake-audio-capture="+wav]});
  const ctx=await browser.newContext(),origin="http://127.0.0.1:"+server.address().port;await ctx.grantPermissions(["microphone"],{origin});const page=await ctx.newPage();
  let decoded=0;const external=[],errors=[];page.on("pageerror",e=>errors.push(String(e)));
  await page.route("**/*",route=>{if(new URL(route.request().url()).origin!==origin){external.push(route.request().url());return route.abort();}return route.continue();});
  await page.exposeFunction("fixtureRecognize",async(base64,headers)=>{
   assert.equal(headers["x-stt-mode"],"tinyasr");assert.equal(headers["x-stt-language"],lang);assert.equal(headers["x-stt-url"],undefined);
   const p=path.join(tmp,"test.pcm");await fs.writeFile(p,Buffer.from(base64,"base64"));
   const result=await exec(bin,[models,lang,p],{timeout:80000});decoded++;return result.stdout.trim();
  });
  await page.addInitScript(()=>{
   const thread={id:"A",mode:"global",messages:[],refs:[],attachments:[]},a=window.audit={opens:0,requests:0,installs:0,sends:0};
   let prefs={mode:"api",url:"",model:""},ready=false;const md=navigator.mediaDevices,get=md.getUserMedia.bind(md);md.getUserMedia=async c=>{a.opens++;return get(c);};
   window.__PV_CHAT_SESSION=1; window.__TAURI__={event:{listen:()=>Promise.resolve()},core:{invoke:async(cmd,p,opt)=>{
    if(cmd==="chat_transcribe"){
     a.requests++;const bytes=new Uint8Array(p);let raw="";for(let i=0;i<bytes.length;i+=16000)raw+=String.fromCharCode(...bytes.subarray(i,i+16000));
     return JSON.stringify({text:await window.fixtureRecognize(btoa(raw),opt.headers)});
    }
    if(cmd!=="chat_bridge")throw Error("unexpected IPC "+cmd);
    const v=JSON.parse(p.payload||"{}");let out={};
    switch(p.method){
     case "chat_history_list":out={threads:[thread]};break;
     case "chat_history_get":case "chat_history_new":out=thread;break;
     case "chat_prefs_get":out={retention_days:0};break;
     case "shell":out={platform:"windows",mic_can_remember:false,mic_state:1,contexts:[],theme:{}};break;
     case "chat_stt_get":out=prefs;break;case "chat_stt_set":out=prefs=v;break;
     case "tinyasr_status":out={ready,busy:false,downloaded:0,total:35337796};break;
     case "tinyasr_install":if(v.confirmed!==true)throw Error("unexpected download");a.installs++;if(a.networkError)throw Error("ASR_NETWORK");ready=true;break;
     case "tinyasr_cancel_recording":break;
     case "mic_arm":out={ticket:1,capture_epoch:1,asr_job:2};break;
     case "mic_acquired":break;
     case "chat_send":a.sends++;break;
     default:throw Error("unexpected bridge "+p.method);
    }return JSON.stringify(out);
   }}};
  });
  await page.goto(origin+"/chat.html");const q=s=>page.locator(s);const wait=async(fn,ms=12000)=>{const end=Date.now()+ms;while(Date.now()<end){if(await page.evaluate(fn))return;await page.waitForTimeout(70);}throw Error("Timeout: "+await q("#status").innerText()+" / "+await q("#tinyasrStatus").allTextContents());};await q("#mic").click();await q("#dictationMode").waitFor();
  assert.equal(await q("#dictationMode").inputValue(),"tinyasr");assert.equal(await page.evaluate(()=>audit.installs+audit.opens),0);
  await page.evaluate(()=>audit.networkError=true);await q("#tinyasrDownload").click();await wait(()=>document.querySelector("#tinyasrStatus").textContent.includes("Не удалось"));
  assert.equal(await page.evaluate(()=>audit.opens),0);
  await page.evaluate(()=>audit.networkError=false);await q("#tinyasrDownload").click();await wait(()=>document.querySelector("#tinyasrStatus").textContent.includes("установлена"));
  await page.getByLabel("Язык речи").selectOption(lang);await q("#modalOk").click();assert.equal(await page.evaluate(()=>audit.opens),0);
  await q("#mic").click();await wait(()=>document.querySelector("#status").textContent.includes("Идёт запись"));await page.waitForTimeout(750);await page.keyboard.press("Escape");assert.equal(await page.evaluate(()=>audit.requests),0);
  await q("#mic").click();await wait(()=>document.querySelector("#status").textContent.includes("Идёт запись"));await page.waitForTimeout(4100);await q("#mic").click();
  await wait(()=>/hello|speech|recognition|test|радуга|атмосфер|явление/i.test(document.querySelector("#composer").value),85000);
  const draft=await q("#composer").inputValue();assert.equal(await page.evaluate(()=>audit.sends),0);assert.equal(decoded,1);assert.deepEqual(external,[]);assert.deepEqual(errors,[]);
  console.log("PASS: setup, failed download/retry, no mic during download, cancel, real PCM → local native decoder → unsent draft:",draft);
 } finally{await browser?.close();server.close();await fs.rm(tmp,{recursive:true,force:true});}
})().catch(e=>{console.error(e);process.exitCode=1;});
