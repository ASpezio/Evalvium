// Source -> inbox -> viewer & a real request to a loopback-only fake grading provider.
// cargo build --manifest-path tools/devserver/Cargo.toml && PV_BUILD=debug node tools/source_formats_smoke.js
"use strict";
const assert=require("node:assert/strict"), fs=require("node:fs"), os=require("node:os"), path=require("node:path"),http=require("node:http");
const {once}=require("node:events"), {chromium}=require("playwright"), testServers=require("./audit_smoke_server");
(async()=>{
  const tmp=fs.mkdtempSync(path.join(os.tmpdir(),"pv-source-")),works=path.join(tmp,"сдача");
  fs.mkdirSync(works);
  const fixture=file=>fs.readFileSync(path.join(__dirname,"fixtures","source-coursework",file),"utf8");
  const samples=new Map(Object.entries({
    py:fixture("grades.py"), js:fixture("normalize.js"), cpp:fixture("totals.cpp"), ts:"const marker: string = 'TS_MARK';",
    pyw:"def helper():\n    return 'PYW_MARK'",mjs:"export function prepare() {return 'MJS_MARK';}",cjs:"const answer=()=>'CJS_MARK';",
    cc:'int points() { return 1; } // CC_MARK', cxx:'int score() { return 2; } // CXX_MARK',
    hh:'struct Score {}; // HH_MARK', hxx:'enum class Grade { Pass }; // HXX_MARK',
    c:'const char *marker = "C_MARK";',cs:'class Note { const string S = "CS_MARK"; }',
    java:'class Note { static String s = "JAVA_MARK"; }',pas:"begin\n    writeln('PAS_MARK');\nend.",sql:"SELECT\n    'SQL_MARK' AS marker;",
    json:'{\n    "source": "JSON_MARK"\n}',xml:'<item>XML_MARK</item>',css:".sample::before {\n    content: 'CSS_MARK';\n}",
    html:'<h1>HTML_MARK</h1><p>Разметка</p><img src="https://invalid.invalid/passive-probe" alt="Рисунок">',
    tex:fixture("report.tex"),bib:fixture("references.bib"),sty:"\\ProvidesPackage{coursework} % STY_MARK",cls:"\\ProvidesClass{example} % CLS_MARK",
    ipynb:fixture("report.ipynb")
  }));
  function write(ext,name,text){const file=path.join(works,name+"."+ext);fs.writeFileSync(file,ext==="pas"?Buffer.concat([Buffer.from([255,254]),Buffer.from(text,"utf16le")]):Buffer.from(text));return file;}
  const files=new Map(Array.from(samples,([ext,t])=>[ext,write(ext,"Лесовиков Мирон "+ext,t)]));
  const originals=new Map(Array.from(files.values(),f=>[f,fs.readFileSync(f)]));
  const task=path.join(tmp,"ПР1.py");fs.writeFileSync(task,"# TASK_SOURCE_MARK. Оформите сдачу: представьте исходные файлы и текстовые результаты вычисления в ноутбуке.");
  const calls=[], server=http.createServer(async(req,res)=>{res.setHeader("Content-type","application/json");if(req.method!=="POST")return res.end('{"data":[]}');let body="";for await(const s of req)body+=s;calls.push(JSON.parse(body));
    res.end(JSON.stringify({choices:[{finish_reason:"stop",message:{role:"assistant",content:JSON.stringify({grade:5,completeness:100,summary:"Сдача прочитана.",tasks:[{n:"1",status:"верно",comment:"Материалы представлены"}],ai_detected:false,ai_confidence:0,ai_evidence:[],errors:[],rubric:[],variant:""})}}]}));});
  let browser;const servers=testServers();
  try{
    server.listen(0,"127.0.0.1");await once(server,"listening");
    const {api,base}=await servers.server(path.join(tmp,"профиль")), group="Тест-1";
    await api("set_settings",{settings:{onboarded:true,updates:{mode:"manual"},providers:[{id:"s",kind:"openai",name:"Проверка прогонов",model:"source-smoke",base_url:"http://127.0.0.1:"+server.address().port+"/v1",retries:0}],active_provider:"s",sound:false,animations:false,cache_results:false,concurrency:1,double_check:{enabled:false}}});
    const params={group,names:["Лесовиков Мирон"]},plan=await api("operation_preview",{target:"journal_roster",params});
    await api("operation_apply",{target:"journal_roster",params,revision:plan.revision});
    await api("add_paths",{kind:"tasks",paths:[task]});const code=(await api("state")).sets[0].id;
    const planned=await api("intake_plan",{kind:"works",paths:[works],group,code});
    assert.equal(planned.rows.length,files.size);
    for(const [k,file] of files){const view=await api("doc_view",{path:file});
      assert.equal(view.kind,k==="ipynb"?"notebook":k==="html"?"html":"code");
      if(k!=="ipynb")assert.equal(view.text,samples.get(k));
      else {assert.equal(view.editable,false);assert.equal(view.cells.length,3);assert.equal(view.language,"python");assert.deepEqual(view.cells[1].output_kinds,["stdout","stderr","execute_result","display_data","error"]);assert.equal(view.cells[1].execution_count,7);assert.ok(view.cells[1].outputs[4].includes("NB_TRACE")&&!view.cells[1].outputs[4].includes("\x1b"));assert.ok(!JSON.stringify(view).includes("PRIVATE_RICH_DATA"));await assert.rejects(api("doc_save",{path:file,edits:[]}));}
    }
    for(const [ext,expected] of [["py",["Report","average"]],["cpp",["Totals","total"]],["js",["normalize","percent"]],["tex",["Методы","sec:methods"]],["bib",["coursework-example"]],["sty",["coursework"]],["cls",["example"]]]){
      const o=(await api("doc_view",{path:files.get(ext)})).outline;
      assert.deepEqual(o.declarations.map(d=>d.name),expected);
      for(const d of o.declarations)assert.ok(samples.get(ext).split("\n")[d.line-1].includes(d.name));
    }
    // Missing synthetic paths cannot execute even under a misconfigured file association.
    // The safe error is returned before the native shell or decrypted-copy handler is reached.
    for(const ext of ["pyw","mjs","cjs","cc","hxx","ipynb","tex","sty","cls","bib"]){
      await assert.rejects(api("open_path",{path:path.join(tmp,"does-not-exist."+ext)}),/запуск внешней программы отключён/);
    }
    const bad=path.join(tmp,"не ноутбук.ipynb");fs.writeFileSync(bad,'{"cells": []}');
    await assert.rejects(api("doc_view",{path:bad}),/nbformat/);assert.equal((await api("add_paths",{kind:"works",paths:[bad],group,code})).added_ids.length,0);
    browser=await chromium.launch({executablePath:process.env.CHROMIUM ||process.env.PV_CHROMIUM||undefined});const page=await browser.newPage({viewport:{width:950,height:760},reducedMotion:"reduce"}),errors=[],requests=[];
    page.on("pageerror",e=>errors.push(e.message));page.on("request",r=>{if(r.url().includes("invalid.invalid"))requests.push(r.url());});
    await page.goto(base);await page.locator("#app .page-head").waitFor();await page.click('[data-view="works"]');
    await page.selectOption("#addGroup",group);await page.selectOption("#addAssignment",code);
    page.once("dialog",d=>d.accept(files.get("ipynb")));await page.click('[data-pick="works"][data-dir="0"]');await page.waitForFunction(()=>S.state.works.length===1);
    const id=(await api("state")).works[0].id;await page.locator('tr[data-id="'+id+'"] [data-view-doc]').click();
    const modal=page.locator(".dv-modal");await modal.locator(".dv-nb-nav select").waitFor();assert.match(await modal.locator(".dv-nb-content").innerText(),/NB_TITLE/);await modal.locator(".dv-nb-nav select").selectOption("1");
    assert.match(await modal.locator(".dv-nb-content").innerText(),/if ok:\n    print\('IPYNB_MARK'\)/);assert.match(await modal.locator(".dv-nb-content").innerText(),/NB_OUT/);
    assert.deepEqual(await modal.locator(".dv-nb-content h4").allTextContents(),["Исходный код ячейки","Стандартный вывод (stdout)","Поток ошибок (stderr)","Результат выражения","Отображённый результат (текст)","Сохранённая ошибка"]);
    assert.equal(await modal.locator("#dvEdit,#dvSave,#dvSaveAs").count(),0);
    await page.keyboard.press("Escape"); await modal.waitFor({state:"detached"});
    for(const [ext,file] of files)if(ext!=="ipynb"){
      const a=await api("add_paths",{kind:"works",paths:[file],group,code});assert.equal(a.added_ids.length,1,ext);
      await page.evaluate(async path=>{await openDocView(path);},file);
      if(ext==="html"){await page.frameLocator(".dv-frame").getByRole("heading",{name:"HTML_MARK"}).waitFor();assert.equal(requests.length,0);await modal.locator('[data-ctab="code"]').click();}
      await modal.locator(".dv-ta").waitFor();assert.equal(await modal.locator(".dv-ta").inputValue(),samples.get(ext));
      if(["py","cpp","js","mjs","cjs","pyw","tex","bib","sty","cls"].includes(ext))assert.equal(await modal.locator("#dvExt").isVisible(),false);
      if(["py","cpp","js","tex"].includes(ext)){
        const nav=modal.getByRole("combobox",{name:"Перейти к объявлению"});await nav.selectOption({index:2});
        const line=await modal.locator(".dv-ta").evaluate(e=>e.value.slice(e.selectionStart,e.selectionEnd));
        assert.match(line,({py:/def average/,cpp:/int total/,js:/const percent/,tex:/sec:methods/})[ext]);
      }
      await page.keyboard.press("Escape");await modal.waitFor({state:"detached"});
      await api("merge_works",{ids:[id,a.added_ids[0]]});
    }
    const markers=[...samples.keys()].map(ext=>ext.toUpperCase()+"_MARK");
    function check(s){for(const x of [...markers,"NB_TITLE","NB_OUT","NB_WARNING","NB_RESULT","NB_ERROR","NB_TRACE","TASK_SOURCE_MARK","Сохранённый результат","    async def average","[stdout]","[stderr]","[error]","[execute_result]","[display_data]", "<item>XML_MARK</item>","SELECT\n    'SQL_MARK'"])assert.ok(s.includes(x),"Missing "+x);assert.ok(!s.includes("PRIVATE_RICH_DATA")&&!s.includes("PRIVATE_JS_DATA"));assert.ok(s.includes("Читай исходники как текст"));}
    check((await api("prompt_preview",{id})).user);
    // Import a real PDF through the visible file picker, and wait for the real confined PDF reader to prepare source evidence.
    const pdf=path.join(tmp,"Выборка PDF.pdf");
    // Generate the real selectable-text fixture locally; no ignored PDF or user file is required.
    const {PDFDocument,StandardFonts}=require("../ui/vendor/pdf-lib.min.js");
    const document=await PDFDocument.create(), sheet=document.addPage([595,842]);
    sheet.drawText("PDF_VISIBLE_MARK - real selectable text",{x:48,y:760,size:14,font:await document.embedFont(StandardFonts.Helvetica)});
    fs.writeFileSync(pdf,Buffer.from(await document.save()));
    const pdfBytes=fs.readFileSync(pdf);
    await page.reload();await page.click('[data-view="works"]');await page.selectOption("#addGroup",group);await page.selectOption("#addAssignment",code);
    page.once("dialog",d=>d.accept(pdf));
    const [extraction]=await Promise.all([page.waitForResponse(r=>r.url().endsWith("/api/pdf_native_prepare")&&r.request().postDataJSON().source==null),
      page.click('[data-pick="works"][data-dir="0"]')]);
    assert.ok(extraction.ok()); assert.equal((await extraction.json()).backend,"pdfium-8216-confined"); const pdfID=extraction.request().postDataJSON().id;
    const pdfPreview=await api("prompt_preview",{id:pdfID});assert.ok(pdfPreview.user.includes("PDF_VISIBLE_MARK"));

    await page.reload();await page.click('[data-view="check"]');await page.click("#runBtn");try{await page.waitForFunction(()=>!S.run.running&&works().length===2&&works().every(w=>w.outcome?.status==="done"));}catch(e){const st=await api("state");const rows=[];for(const w of st.works){const d=await api("work",{id:w.id});rows.push({id:w.id,needs_pdf:w.needs_pdf,status:w.outcome?.status,outcome:d.outcome,notes:d.notes});}console.error("Synthetic source check state:",JSON.stringify({rows,calls:calls.map(c=>({model:c.model,roles:c.messages?.map(m=>m.role),vision:c.messages?.some(m=>Array.isArray(m.content))})),dialogs:await page.locator('[role=dialog],.ask-veil.on,.modal-veil.on').allTextContents()}).slice(0,3200));throw e;}
    const bodies=calls.filter(c=>c.model==="source-smoke"&&Array.isArray(c.messages)).map(c=>c.messages.filter(m=>m.role==="user").map(m=>m.content).join("\n"));
    check(bodies.find(s=>s.includes("IPYNB_MARK"))||"");
    assert.ok(bodies.some(s=>s.includes("PDF_VISIBLE_MARK")&&s.includes("real selectable text")));
    assert.deepEqual(fs.readFileSync(pdf),pdfBytes);
    for(const [f,b]of originals)assert.deepEqual(fs.readFileSync(f),b);assert.deepEqual(errors,[]);assert.deepEqual(requests,[]);
    console.log("OK: 25 исходных форматов и настоящий текстовый PDF: штатный импорт файлов и пакета, исходное задание, навигация Python/C++/JS по строкам, LaTeX/BibTeX по исходным строкам, IPYNB по ячейкам и типам вывода, изолированный PDFium → ядро → запрос; только локальный тестовый HTTP-запрос, исходники не изменены.");
  }finally{await browser?.close();await servers.close();if(server.listening)await new Promise(r=>server.close(r));fs.rmSync(tmp,{force:true,recursive:true});}
})().catch(e=>{console.error(e);process.exitCode=1;});
