"use strict";
// Actual chat entry point and controls. Synthetic bilingual submission, no model/service/device calls.
const assert=require("node:assert/strict"), http=require("node:http"), fs=require("node:fs/promises"), path=require("node:path"), {chromium}=require("playwright");
(async()=>{
  const root=path.resolve(__dirname,"../ui"), errors=[], outside=[];
  const server=http.createServer(async(req,res)=>{
    try{
      const file=path.resolve(root,"."+new URL(req.url,"http://localhost").pathname);
      if(!file.startsWith(root+path.sep))throw Error();
      const type={".js":"text/javascript",".html":"text/html; charset=utf-8",".css":"text/css",".woff2":"font/woff2"}[path.extname(file)]||"application/octet-stream";
      const bytes=await fs.readFile(file);res.writeHead(200,{"content-type":type});res.end(bytes);
    }catch{res.writeHead(404);res.end();}
  });
  let browser;try{
    await new Promise(resolve=>server.listen(0,"127.0.0.1",resolve));
    browser=await chromium.launch({executablePath:process.env.PV_CHROMIUM});const page=await browser.newPage();
    page.setDefaultTimeout(6000);page.on("pageerror",e=>errors.push(String(e)));
    await page.route("**/*",route=>new URL(route.request().url()).hostname==="127.0.0.1"?route.continue():(outside.push(route.request().url()),route.abort()));
    await page.addInitScript(()=>{
      window.fixture={lang:"en",writes:[],statusReads:0};
      const thread={id:"qa",mode:"global",title:"Отзыв",messages:[{body:"Источник",role:"user"},{body:"Русский ответ: Журнал [[S1|Источник]]",role:"assistant",status:"done",external_safe:false,
        citations:[{source:"S1",source_label:"Файл",quote:"Источник",match:"exact",hallucinated:false,locations:[{start:0,end:8}]}]}],
        refs:[{kind:"student",id:"42",label:"Студент"}],attachments:[]};
      window.__TAURI__={event:{listen:()=>Promise.resolve()},core:{invoke:async(cmd,p)=>{
        if(cmd!=="chat_bridge")throw Error("unexpected command: "+cmd);
        let value={};switch(p.method){
          case "chat_prefs_get":value={retention_days:90};break;
          case "chat_history_list":value={threads:[thread]};break;
          case "chat_history_get":value=thread;break;
          case "chat_stt_get":value={mode:"windows",url:"",model:""};break;
          case "tinyasr_status":window.fixture.statusReads++;value={ready:false,busy:false,downloaded:0,total:35337796};break;
          case "shell":value={layout:"docked",mic_state:1,mic_can_remember:false,platform:"linux",ui_language:window.fixture.lang,contexts:[],theme:{}};break;
          default:window.fixture.writes.push(p.method);throw Error("unexpected operation: "+p.method);
        }return JSON.stringify(value);
      }}};
    });
    await page.goto("http://127.0.0.1:"+server.address().port+"/chat.html");
    await page.locator('html[lang="en"] #mode').getByText("General chat",{exact:true}).waitFor();
    assert.equal(await page.title(),"Evalvium — AI chat");
    assert.equal(await page.locator("#send").innerText(),"Send");
    assert.equal(await page.locator("#historyToggle").getAttribute("aria-label"),"Chat history");
    assert.equal(await page.locator("#composer").getAttribute("placeholder"),"Ask the model a question. Use @ to add a source.");
    assert.equal(await page.locator(".chat-source-status").textContent(),"Exact match");
    assert.deepEqual(await page.locator("#messages q").allTextContents(),["Источник","Источник"]);
    assert.equal(await page.locator(".message.user .body").textContent(),"Источник");
    assert.match(await page.locator(".message.assistant .body").textContent(),/Русский ответ: Журнал/);
    assert.equal(await page.locator("#refs b").textContent(),"Студент");
    await page.getByRole("button",{name:"Chat history"}).click();
    assert.equal(await page.locator("#threadList .thread button").first().innerText(),"Отзыв");
    await page.getByRole("button",{name:"Close history"}).click();
    await page.getByRole("button",{name:"Dictation",exact:true}).click();
    assert.equal(await page.locator("#modalTitle").innerText(),"Dictation and microphone");
    assert.equal(await page.locator("#dictationMode option[value=windows]").count(),0);
    assert.equal(await page.locator("#rememberMicPermission").count(),0);
    await page.locator("#tinyasrStatus").getByText("Model not installed.",{exact:true}).waitFor();
    assert.equal(await page.evaluate(()=>fixture.statusReads),1);
    await page.getByRole("button",{name:"Cancel",exact:true}).last().click();
    const draft="Не переводить: Отмена <пример> 😀";await page.locator("#composer").fill(draft);
    await page.evaluate(()=>{const e=document.querySelector("#composer");e.setSelectionRange(3,8);fixture.lang="ru";});
    await page.locator('html[lang="ru"] #mode').getByText("Свободный диалог",{exact:true}).waitFor();
    assert.equal(await page.title(),"Evalvium — Диалог с ИИ");assert.equal(await page.locator("#send").innerText(),"Отправить");
    assert.equal(await page.locator("#mode").textContent(),"Свободный диалог");
    assert.equal(await page.locator(".chat-source-status").textContent(),"Точное совпадение");
    assert.deepEqual(await page.locator("#messages q").allTextContents(),["Источник","Источник"]);
    assert.equal(await page.locator("#composer").inputValue(),draft);
    assert.deepEqual(await page.locator("#composer").evaluate(e=>[e.selectionStart,e.selectionEnd]),[3,8]);
    assert.deepEqual(await page.evaluate(()=>fixture.writes),[]);assert.deepEqual(errors,[]);assert.deepEqual(outside,[]);
    console.log("OK: actual chat.html switched English → Russian; labels, placeholder, citation provenance, unchanged student/model text and unsent draft; no Windows microphone actions or external requests.");
  }finally{if(browser)await browser.close();await new Promise(r=>server.close(r));}
})().catch(e=>{console.error(e);process.exitCode=1;});
