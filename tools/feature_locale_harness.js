"use strict";
// Real checking routes in both UI languages, on an isolated local profile.
const fs=require("node:fs"),path=require("node:path"),os=require("node:os"),{chromium}=require("playwright"),pool=require("./audit_smoke_server")(),run=require("./locale_checking_smoke");
const temp=fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-locale-"));
(async()=>{let b;try{const {base,api}=await pool.server(path.join(temp,"profile"));
  await api("set_settings",{settings:{ui:{detail_level:"professional"},onboarded:true,updates:{mode:"manual"},ui_language:"ru",sound:false,animations:false}});
  b=await chromium.launch({executablePath:process.env.CHROMIUM||process.env.PV_CHROMIUM||undefined});await run(b,base);
  console.log("PASS: RU/EN checking routes, original labels and native-only controls.");
}finally{await b?.close();await pool.close();fs.rmSync(temp,{recursive:true,force:true});}})().catch(e=>{console.error(e);process.exitCode=1;});
