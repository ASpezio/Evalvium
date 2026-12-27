"use strict";
const assert=require("node:assert/strict"),fs=require("node:fs"),path=require("node:path"),os=require("node:os"),pool=require("./audit_smoke_server")(),temp=fs.mkdtempSync(path.join(os.tmpdir(),"pv-course-transfer-"));
(async()=>{try{
 const original=path.join(temp,"origin"),target=path.join(temp,"target"),src=(await pool.server(original)).api,dst=(await pool.server(target)).api;
 const task=path.join(temp,"ПР1.txt");fs.writeFileSync(task,"Вариант 1\nCalibrate chromatography equipment and compare observations.");
 const added=await src("add_paths",{kind:"tasks",scope:"QA group",semester:"1",paths:[task]}),scope=added.sets[0].id;
 for(const api of [src,dst])await api("set_settings",{settings:{onboarded:true,updates:{mode:"manual"}}});
 await src("course_assist_add",{scope,name:"Synthetic course.pdf",pages:[{page:4,text:"Chromatography equipment calibration requires repeated measurements and comparison of observations."}]});
 await src("course_assist_save_template",{title:"Fixture template",prompt:"Use rubric",tags:["synthetic"],rubric:null});
 await src("course_assist_scope",{scope,enabled:true,confirmed:true});
 const parts={settings:true,session:true,curriculum:true,files:true,journal:false,results:false,looks:false,keys:false,encrypt:true};
 const file=path.join(temp,"protected.proverka"),exp=await src("export_all",{path:file,parts});
 assert.equal(exp.encrypted,true);assert.equal(exp.counts.course_materials,1);assert.equal(exp.counts.course_templates,1);
 assert.ok(!fs.readFileSync(file).includes(Buffer.from("Chromatography equipment")));
 await assert.rejects(dst("import_all",{path:file,parts,code:"wrong"}));
 const result=await dst("import_all",{path:file,parts,code:exp.package_code,package_code:exp.package_code});
 assert.equal(result.skipped_course,0);const data=await dst("course_assist_state");assert.equal(data.materials.length,1);assert.equal(data.library.length,1);assert.notEqual(data.scopes[scope],true);
 assert.equal((await dst("course_assist_search",{scope,query:"chromatography calibration"})).hits[0].page,4);
 await dst("undo");
 const after=await dst("course_assist_state");assert.deepEqual(after.materials,[]);assert.deepEqual(after.library,[]);
 const partial=await src("export_all",{path:path.join(temp,"partial.proverka"),parts:{...parts,encrypt:false,groups:["QA group"]}});
 assert.ok(!partial.counts.course_materials&&!partial.counts.course_templates);
 console.log("PASS: encrypted profile transfer carries assignment-bound materials and tagged library without consent; wrong code refused, undo restores absence, partial export excludes course data.");
 }finally{await pool.close();fs.rmSync(temp,{recursive:true,force:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
