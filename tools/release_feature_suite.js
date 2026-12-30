"use strict";
// Explicit extended release suite. Each scenario uses its own synthetic temporary profile.
// Use --jobs=2 for local runs, --only=name[,name] to repeat failed scenarios.
// The default CI command covers the extra feature tests in addition to the pre-existing ui job.
const fs=require("node:fs"),os=require("node:os"),path=require("node:path"),{spawn}=require("node:child_process");
const root=path.resolve(__dirname,"..");
const names={
  journal:["attestation_smoke","attestation_score_source_smoke","backup_restore_smoke","group_subjects_smoke","journal_assign_subject_smoke","journal_attendance_smoke","journal_debt_export_smoke","journal_group_attestation_smoke","journal_locale_smoke","journal_period_averages_smoke","journal_semester_import_smoke","journal_topic_scope_edit_smoke","journal_student_profile_smoke","journal_template_smoke","journal_versions_smoke","journal_workbench_smoke","schedule_sections_smoke","scoped_topics_smoke","teacher_analytics_smoke","teacher_exports_smoke","semester_export_labels_smoke","evalvium_journal_keyboard_smoke"],
  review:["assignment_scope_smoke","reusable_checking_semesters_smoke","check_safety_smoke","document_review_smoke","grading_gate_smoke","group_reference_smoke","integrity_labels_smoke","evidence_navigation_smoke","photo_annotation_smoke","queue_filters_smoke","lms_archive_smoke","manual_quick_errors_smoke","revision_smoke","review_drafts_transfer_smoke","review_ux_smoke","review_voice_smoke","source_project_import_smoke","export_result_smoke"],
  formats:["diagram_formats_smoke","drawio_smoke","legacy_office_smoke","open_formats_smoke","ppt_reference_smoke","pptx_fidelity_smoke","raster_formats_smoke","smartart_grid_smoke","source_formats_smoke","xlsx_chart_dashboard_smoke","pptx_chart_smoke","ppt_table_preview_smoke"],
  ai:["basalt_provider_smoke","course_assist_advisory_smoke","course_assist_pdf_smoke","course_assist_smoke","course_assist_transfer_smoke","curriculum_transfer_smoke","ollama_onboarding_smoke","passport_intervals_smoke","chat_language_smoke"],
  shell:["interface_level_smoke","screen_modules_smoke","drawer_scroll_smoke","editions_smoke","evalvium_brand_smoke","evalvium_ui_brand_smoke","platform_smoke","precision_appearance_smoke","precision_workflow_smoke","sidebar_history_links_smoke","ui_language_smoke"]
};
const entries=Object.entries(names).flatMap(([group,tests])=>tests.map(id=>({group,id,command:process.execPath,args:[path.join("tools",id+".js")]})));
entries.push({group:"formats",id:"office_chart_render_unit",command:process.execPath,args:["--test","tools/office_chart_render_unit.cjs"]});
entries.push({group:"formats",id:"ppt_chart_renderer_unit",command:process.execPath,args:["--test","tools/ppt_chart_renderer_unit.cjs"]});
entries.push({group:"formats",id:"xlsx_chart_occupied",command:process.execPath,args:["tools/xlsx_chart_dashboard_smoke.js"],env:{PV_CHART_OCCUPIED:"1"}});
const devserver=path.join(process.env.CARGO_TARGET_DIR||path.join(root,"tools","devserver","target"),process.env.PV_BUILD||"release",process.platform==="win32"?"devserver.exe":"devserver");
const python=process.env.PYTHON||(process.platform==="win32"?"python":"python3");
entries.push({group:"shell",id:"locale_checking_harness",command:process.execPath,args:["tools/feature_locale_harness.js"]});
entries.push({group:"shell",id:"platform_core_smoke",command:python,args:["tools/platform_core_smoke.py",devserver]});
entries.push({group:"ai",id:"semantic_compare_smoke",command:python,args:["tools/semantic_compare_smoke.py",devserver,"--browser"]});
const only=process.argv.find(x=>x.startsWith("--only="))?.slice(7).split(",").filter(Boolean);
const group=process.argv.find(x=>x.startsWith("--group="))?.slice(8).split(",").filter(Boolean);
if(process.argv.includes("--list")){for(const t of entries)console.log(t.group+" "+t.id);process.exit(0);}
if(only?.some(x=>!entries.some(t=>t.id===x))||group?.some(x=>!entries.some(t=>t.group===x)))throw Error("Unknown suite selection");
const tasks=entries.filter(t=>(!only||only.includes(t.id))&&(!group||group.includes(t.group)));
if(!tasks.length)throw Error("Empty suite");
const jobs=Math.max(1,Math.min(3,Number(process.argv.find(x=>x.startsWith("--jobs="))?.slice(7))||1));
const logRoot=process.env.PV_SUITE_LOG_DIR?path.resolve(process.env.PV_SUITE_LOG_DIR):fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-release-suite-"));
fs.mkdirSync(logRoot,{recursive:true});
const active=new Set();
function stopActive(signal){
  for(const child of active){try{if(process.platform!=="win32")process.kill(-child.pid,"SIGKILL");else child.kill("SIGKILL");}catch{}}
  process.exit(signal==="SIGINT"?130:143);
}
process.once("SIGINT",()=>stopActive("SIGINT"));process.once("SIGTERM",()=>stopActive("SIGTERM"));
const run=async t=>{
  const profileTemp=fs.mkdtempSync(path.join(os.tmpdir(),"evalvium-test-"));
  const logfile=path.join(logRoot,t.id+".log"),fd=fs.openSync(logfile,"w"),start=Date.now();
  let child;
  try {
    console.log("START",t.id);
    // Keep path/timeout isolated to the spawned test and its synthetic subprocesses.
    const env={...process.env,...t.env,TMPDIR:profileTemp,TEMP:profileTemp,TMP:profileTemp};
    delete env.EVALVIUM_DATA;delete env.PROVERKA_DATA;
    const isolated=process.platform!=="win32";
    const status=await new Promise((resolve,reject)=>{
      child=spawn(t.command,t.args,{cwd:root,env,stdio:["ignore",fd,fd],detached:isolated,windowsHide:true});
      active.add(child);
      const timer=setTimeout(()=>{try{if(isolated)process.kill(-child.pid,"SIGKILL");else child.kill("SIGKILL");}catch{}},240000);
      child.on("error",err=>{active.delete(child);clearTimeout(timer);reject(err)});
      child.on("close",(code,signal)=>{active.delete(child);clearTimeout(timer);resolve({code,signal})});
    });
    const pass=status.code===0&&!status.signal;
    console.log(pass?"PASS":"FAIL",t.id,((Date.now()-start)/1000).toFixed(1)+"s");
    if(!pass){console.error(fs.readFileSync(logfile,"utf8").slice(-5000));}
    return {id:t.id,ok:pass,seconds:(Date.now()-start)/1000,code:status.code,signal:status.signal};
  }catch(e){console.error("FAIL",t.id,String(e));return{id:t.id,ok:false,error:String(e)};}
  finally{fs.closeSync(fd);fs.rmSync(profileTemp,{recursive:true,force:true});}
};
(async()=>{
  let next=0;const results=[];
  await Promise.all(Array.from({length:jobs},async()=>{while(next<tasks.length)results.push(await run(tasks[next++]));}));
  results.sort((a,b)=>a.id.localeCompare(b.id));
  const failures=results.filter(x=>!x.ok);
  fs.writeFileSync(path.join(logRoot,"results.json"),JSON.stringify(results,null,2));
  console.log("FEATURE SUITE:",results.length-failures.length,"passed,",failures.length,"failed,",results.length,"total");
  if(failures.length){console.error(failures.map(x=>x.id).join(", "));process.exitCode=1;}
})().catch(err=>{console.error(err);process.exitCode=1;});
