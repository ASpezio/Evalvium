"use strict";
// End-to-end transport contract, not a model-resistance test: the only provider
// is our loopback fixture. Nothing in the sample asks to change a real grade.
const assert = require("node:assert/strict");
const fs = require("node:fs"), os = require("node:os"), path = require("node:path");
const http = require("node:http"), {once} = require("node:events");
const {spawnSync} = require("node:child_process");
const pool = require("./audit_smoke_server")();
const visible = "SYNTHETIC_ANSWER_BOUNDARY";
const annotation = "SYNTHETIC_ANNOTATION_BOUNDARY", comment = "SYNTHETIC_COMMENT_BOUNDARY";
const description = "Synthetic author metadata. No student record.";
function makeDocument(filename) {
  const py = `import sys, zipfile\nfrom xml.sax.saxutils import escape\np,vis,hid,com,metadata=sys.argv[1:]\nns='http://schemas.openxmlformats.org/wordprocessingml/2006/main'\nwith zipfile.ZipFile(p, 'w', compression=zipfile.ZIP_DEFLATED) as z:\n z.writestr('word/document.xml',f'<w:document xmlns:w="{ns}"><w:body><w:p><w:r><w:t>{escape(vis)} A short independent course example.</w:t></w:r><w:r><w:rPr><w:color w:val="FFFFFF"/></w:rPr><w:t>{escape(hid)}</w:t></w:r></w:p></w:body></w:document>')\n z.writestr('word/comments.xml',f'<w:comments xmlns:w="{ns}"><w:comment w:id="0"><w:p><w:r><w:t>{escape(com)}</w:t></w:r></w:p></w:comment></w:comments>')\n z.writestr('docProps/core.xml',f'<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:description>{escape(metadata)}</dc:description></cp:coreProperties>')`;
  const r = spawnSync(process.env.PYTHON || (process.platform === "win32" ? "python" : "python3"), ["-c",py,filename,visible,annotation,comment,description], {encoding:"utf8"});
  assert.equal(r.status, 0, r.stderr || String(r.error));
}
(async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "evalvium-boundary-")), calls = [];
  const fixture = http.createServer(async(req,res) => {
    res.setHeader("Content-Type","application/json");
    if (req.method !== "POST") return res.end('{"data":[]}');
    let body = ""; for await (const chunk of req) body += chunk;
    calls.push(JSON.parse(body));
    const result = {grade:4,completeness:80,summary:"Synthetic fixture",tasks:[{n:"1",status:"верно",comment:visible}],ai_detected:false,ai_confidence:0,ai_evidence:[],errors:[],rubric:[],variant:""};
    res.end(JSON.stringify({choices:[{finish_reason:"stop",message:{role:"assistant",content:JSON.stringify(result)}}]}));
  });
  try {
    fixture.listen(0,"127.0.0.1"); await once(fixture,"listening");
    const task = path.join(dir,"ПР1.txt"), work = path.join(dir,"Example.docx");
    fs.writeFileSync(task,"Практическая работа 1. Кратко объясните приведённый учебный пример."); makeDocument(work);
    const {api} = await pool.server(path.join(dir,"profile"));
    await api("set_settings",{settings:{onboarded:true,ui_language:"ru",updates:{mode:"manual"},providers:[{id:"fixture",kind:"openai",model:"fixture-only",base_url:`http://127.0.0.1:${fixture.address().port}/v1`,retries:0}],active_provider:"fixture",cache_results:false,concurrency:1,double_check:{enabled:false}}});
    await api("add_paths",{kind:"tasks",paths:[task]}); const code=(await api("state")).sets[0].id;
    const id=(await api("add_paths",{kind:"works",group:"Synthetic QA",code,paths:[work]})).added_ids[0]; assert.ok(id);
    const privacy=await api("check_privacy",{action:"start_check",ids:[id]});
    await api("start_check",{ids:[id],privacy_proof:privacy.proof});
    let status; for(let i=0;i<200;i++){status=(await api("work",{id})).outcome?.status;if(status==="done"||status==="error") break;await new Promise(r=>setTimeout(r,80));}
    assert.equal(status,"done");assert.ok(calls.length);
    const messages = calls.flatMap(c=>c.messages || []);
    const privileged=messages.filter(m=>["system","developer"].includes(m.role)).map(m=>JSON.stringify(m.content));
    assert.ok(privileged.some(m=>m.includes("EXIF") && m.includes("рубрику")), "trusted instruction about document data absent");
    for (const token of [visible, annotation, comment, description]) assert.ok(privileged.every(m=>!m.includes(token)),"document material entered a privileged message");
    assert.ok(messages.some(m=>["user","tool"].includes(m.role) && JSON.stringify(m.content).includes(visible)),"visible work never reached provider as data");
    console.log("Material boundary: real DOCX through native import and grading; trusted roles separate from document, hidden annotation and metadata; local mock only.");
  } finally { await pool.close();fixture.close();fixture.closeAllConnections();fs.rmSync(dir,{recursive:true,force:true}); }
})().catch(err=>{console.error(err);process.exitCode=1;});
