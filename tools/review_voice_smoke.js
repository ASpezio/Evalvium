"use strict";
// Test the isolated voice dialog with synthetic capture + local IPC substitute.
// No real microphone, permissions, server, models, audio files or network are used.
const assert=require("node:assert/strict"),path=require("node:path"),{chromium}=require("playwright");
(async()=>{const browser=await chromium.launch({executablePath:process.env.CHROMIUM||process.env.PV_CHROMIUM||undefined});try{
 const page=await browser.newPage({viewport:{width:320,height:680}});
 await page.addScriptTag({path:path.resolve("ui/review-voice.js")});
 await page.evaluate(()=>{
  window.PVI18n={t:(ru,en)=>en};
  const calls=window.voiceCalls=[];
  window.MediaRecorder={isTypeSupported:()=>true};
  window.ChatDictation={maxMs:120000,capture:(s,m,l,cb)=>({stop(discard){calls.push(["stop",discard]);if(!discard){cb.enqueue(new Blob([new Uint8Array([0x52,0x49,0x46,0x46])],{type:"audio/wav"}));cb.done();}}})};
  window.voiceTestDeps={
    native:true,api:async(method,p)=>{calls.push([method,p]);if(method==="review_voice_begin")return {configured:true,url:"http://127.0.0.1:8000/v1/audio/transcriptions",model:"synthetic"};if(method==="mic_arm")return {ticket:1,capture_epoch:2};return {};},
    invoke:async(bytes,headers)=>{calls.push(["transcribe",Array.from(bytes),headers]);return {text:"Synthetic transcript"};},
    openInput:async()=>({}),acknowledgeMic:async()=>{},micProblem:e=>String(e),configureStt:async()=>{},releaseTracks:()=>calls.push(["release"])
  };
  void ReviewVoice.open("a".repeat(32),voiceTestDeps);
 });
 await page.click("#reviewVoiceStart");await page.click("#reviewVoiceStop");
 await page.waitForFunction(()=>!document.querySelector("#reviewVoiceRecognize").disabled);
 assert.ok(await page.locator("audio").isVisible());assert.ok(!(await page.evaluate(()=>voiceCalls.some(x=>x[0]==="transcribe"))));
 await page.click("#reviewVoiceRecognize");await page.waitForFunction(()=>document.querySelector("#reviewVoiceText").value==="Synthetic transcript");
 await page.fill("#reviewVoiceText","Edited by teacher");assert.ok(!(await page.evaluate(()=>voiceCalls.some(x=>x[0]==="review_voice_return"))));
 await page.click("#reviewVoiceInsert");await page.locator("#reviewVoiceDialog").waitFor({state:"detached"});
 const calls=await page.evaluate(()=>voiceCalls);assert.equal(calls.find(x=>x[0]==="transcribe")[2]["x-stt-consent"],"no");
 assert.ok(calls.find(x=>x[0]==="transcribe")[2]["x-stt-url"].startsWith("http://127.0.0.1:"));
 assert.equal(calls.find(x=>x[0]==="review_voice_return")[1].text,"Edited by teacher");
 // Cancel before transcription: no audio payload or result.
 await page.evaluate(()=>void ReviewVoice.open("b".repeat(32),voiceTestDeps));
 await page.click("#reviewVoiceStart");await page.click("#reviewVoiceCancel");await page.locator("#reviewVoiceDialog").waitFor({state:"detached"});
 assert.equal((await page.evaluate(()=>voiceCalls)).filter(x=>x[0]==="transcribe").length,1);
 // Permission denial stays editable and does not create a request.
 await page.evaluate(()=>{voiceTestDeps.openInput=async()=>{throw new Error("Permission denied")};void ReviewVoice.open("c".repeat(32),voiceTestDeps);});
 await page.click("#reviewVoiceStart");await page.getByText("Permission denied",{exact:false}).waitFor();
 await page.click("#reviewVoiceCancel");await page.locator("#reviewVoiceDialog").waitFor({state:"detached"});
 assert.equal((await page.evaluate(()=>voiceCalls)).filter(x=>x[0]==="transcribe").length,1);
 console.log("PASS: synthetic microphone, stop/preview, local-only recognition, edit and explicit insert, cancellation and permission denial");
 }finally{await browser.close();}})().catch(e=>{console.error(e);process.exitCode=1;});
