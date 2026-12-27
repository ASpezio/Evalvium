"use strict";
// Real Rust audit + XLSX/text parsing + local mock model + actual review UI.
// All fixture names/text/grades are synthetic, no external model or account.
const A=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),os=require('node:os'),http=require('node:http');
const {once}=require('node:events'),{execFileSync}=require('node:child_process'),{chromium}=require('playwright'),pool=require('./audit_smoke_server')();
const tmp=fs.mkdtempSync(path.join(os.tmpdir(),'evalvium-evidence-nav-'));
function makeBook(file,changed=false){
 const cell=(ref,value)=>`<c r="${ref}" t="inlineStr"><is><t>${value}</t></is></c>`;
 const sheet=rows=>`<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>${rows}</sheetData></worksheet>`;
 const entries={
 '[Content_Types].xml':'<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>',
 '_rels/.rels':'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>',
 'xl/workbook.xml':'<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Продажи" sheetId="1" r:id="rId1"/><sheet name="Свод" sheetId="2" r:id="rId2"/></sheets></workbook>',
 'xl/_rels/workbook.xml.rels':'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/></Relationships>',
 'xl/worksheets/sheet1.xml':sheet(`<row r="1">${cell('A1','Выручка')}${cell('B1','EXCEL_EVIDENCE_FIXTURE')}</row><row r="2">${cell('A2','Итог периода')}<c r="B2"><v>125</v></c></row><row r="10">${cell('A10','Сверхвыручка')}</row>`),
 'xl/worksheets/sheet2.xml':sheet(`<row r="2">${cell('B2',changed?'Затраты':'Выручка')}<c r="C2"><v>29</v></c></row>`)
 };
 execFileSync(process.env.PV_PYTHON||(process.platform==='win32'?'python':'python3'),['-c','import sys,json,zipfile\nwith zipfile.ZipFile(sys.argv[1],"w",zipfile.ZIP_DEFLATED) as z:\n for k,v in json.load(sys.stdin).items(): z.writestr(k,v)',file],{input:JSON.stringify(entries)});
}
const textSource=['TEXT_EVIDENCE_FIXTURE','Результат расчёта: 17','Независимый промежуточный текст','Результат расчёта: 23','Уникальный дословный фрагмент ответа.'].join('\n');
const makeReply=excel=>({variant:'',completeness:100,ai_detected:false,ai_confidence:0,ai_evidence:[],grade:4,rubric:[],summary:'Синтетический разбор.',tasks:excel?[
 {n:'1',status:'частично',comment:'Заголовок «Выручка» требует сверки.'},
 {n:'2',status:'частично',comment:'Не задано условное форматирование.'},
 {n:'3',status:'частично',comment:'Сверить «Выручкя».'},
 {n:'4',status:'частично',comment:'Неясно: «Несуществующая таблица дивидендов».'},
 {n:'5',status:'частично',comment:'В ячейке Свод!B2 проверьте оформление.'}
]:[
 {n:'1',status:'частично',comment:'Сверьте «Результат расчёта».'},
 {n:'2',status:'частично',comment:'Уточнить «Уникальный дословный фрагмент ответа».'}
],errors:[{type:'оформление',topic:'Синтетическая тема',description:excel?'Не задано условное форматирование.':'Проверить структуру пояснения.',quote:'',deduction:1,criterion:'',points_lost:0}]});
const calls=[],model=http.createServer(async(req,res)=>{res.setHeader('Content-Type','application/json');if(req.method!=='POST')return res.end('{"data":[]}');let body='';for await(const x of req)body+=x;const data=JSON.parse(body);calls.push(data);const excel=JSON.stringify(data.messages||[]).includes('EXCEL_EVIDENCE_FIXTURE');res.end(JSON.stringify({choices:[{finish_reason:'stop',message:{role:'assistant',content:JSON.stringify(makeReply(excel))}}]}));});
(async()=>{let browser;
 try {
  const book=path.join(tmp,'Учебный расчёт.xlsx'),txt=path.join(tmp,'Учебный текст.txt');makeBook(book);fs.writeFileSync(txt,textSource);
  const original=fs.readFileSync(book);
  model.listen(0,'127.0.0.1');await once(model,'listening');
  const profile=path.join(tmp,'profile'),client=await pool.server(profile),{api,base}=client;
  await api('set_settings',{settings:{onboarded:true,ui_language:'ru',sound:false,animations:false,updates:{mode:'manual'},providers:[{id:'fixture',kind:'openai',name:'Synthetic fixture',model:'fixture',base_url:`http://127.0.0.1:${model.address().port}/v1`,retries:0}],active_provider:'fixture',journal_auto:false,cache_results:false,concurrency:1,double_check:{enabled:false},look_style:'precision',theme:'precision-light'}});
  const added=await api('add_paths',{kind:'works',paths:[book,txt],group:'Synthetic QA',free_check:true});A.equal(added.works.length,2);
  const byName=n=>added.works.find(w=>w.name===n).id,bookId=byName(path.basename(book)),txtId=byName(path.basename(txt));
  const work=id=>api('work',{id});
  browser=await chromium.launch({executablePath:process.env.CHROMIUM||undefined});
  const p=await browser.newPage({viewport:{width:1480,height:1040},reducedMotion:'reduce'}),errors=[],requests=[];
  p.on('pageerror',e=>errors.push(String(e)));p.on('request',r=>requests.push(new URL(r.url()).pathname));p.setDefaultTimeout(20000);
  await p.goto(base);await p.locator('[data-view="check"]').click();await p.locator('#runBtn').click();
  await p.waitForFunction(()=>!S.run.running&&works().length===2&&works().every(w=>w.outcome.status==='done'),{},{timeout:30000});
  A.ok(calls.length>=2);A.ok(calls.some(c=>JSON.stringify(c.messages).includes('Одно слово или заголовок столбца не доказывает ошибку')));
  const preview=await api('prompt_preview',{id:bookId});A.ok(preview.user.includes('EXCEL_EVIDENCE_FIXTURE'));
  const bookReview=await work(bookId),textReview=await work(txtId);
  A.equal(bookReview.outcome.llm.tasks[0].quotes[0].match,'multiple');A.equal(bookReview.outcome.llm.tasks[0].quotes[0].match_count,2);A.ok(bookReview.outcome.llm.tasks[0].hallucinated);
  A.equal(bookReview.outcome.llm.tasks[1].quote_state,'none');A.equal(bookReview.outcome.llm.tasks[2].quotes[0].match,'similar');A.equal(bookReview.outcome.llm.tasks[3].quotes[0].match,'missing');
  const grades=()=>Promise.all([work(bookId),work(txtId)]).then(xs=>xs.map(w=>[w.outcome.final_grade,w.outcome.grade,w.outcome.llm.hallucinations,w.outcome.override_grade]));
  const before=await grades();
  await p.locator('[data-view="works"]').click();
  const open=async id=>{await p.locator(`tr[data-id="${id}"] .item-title`).click();await p.locator('#drawer.on .wk-tasks').waitFor();};
  const choose=async i=>{const row=p.locator('.wk-tasks .task-row').nth(i);await row.locator('[data-proof]').click();await row.locator('.wk-source').waitFor();return row.locator('.wk-source');};
  await open(bookId);const matches=await choose(0);
  await matches.getByText('Дословная цитата найдена несколько раз; место не уточнено.',{exact:false}).waitFor();
  const real=matches.locator('.wk-match-option').filter({hasText:'Учебный расчёт.xlsx'});A.equal(await real.count(),2);A.ok(await real.filter({hasText:'Продажи!A1'}).count());A.ok(await real.filter({hasText:'Свод!B2'}).count());A.equal(await real.filter({hasText:'A10'}).count(),0);
  await real.filter({hasText:'Свод!B2'}).click();await p.locator('#wkReader .dv-tab.on').filter({hasText:'Свод'}).waitFor();await p.waitForFunction(()=>document.querySelector('#wkReader #dvRef')?.textContent==='B2');
  if(process.env.PV_EVIDENCE_CAPTURES){fs.mkdirSync(process.env.PV_EVIDENCE_CAPTURES,{recursive:true});await p.locator('.wk-tasks').first().evaluate(e=>e.scrollIntoView({block:'start'}));await p.screenshot({path:path.join(process.env.PV_EVIDENCE_CAPTURES,'after-excel-match.png'),animations:'disabled'});}
  // Clicking a stored candidate after an external synthetic edit cannot open a stale quote.
  makeBook(book,true);try{await real.filter({hasText:'Свод!B2'}).click();await matches.getByText('Источник изменился или недоступен.',{exact:false}).waitFor();}finally{fs.writeFileSync(book,original);}
  const absent=await choose(1);await absent.getByText('Модель не привела дословную цитату.',{exact:false}).waitFor();A.equal(await absent.locator('.wk-match-option').count(),0);
  const similar=await choose(2);await similar.getByText('Похожий фрагмент, но дословного совпадения',{exact:false}).waitFor();A.equal(await similar.locator('.wk-match-option').count(),0);
  const missing=await choose(3);await missing.getByText('Цитата не найдена в сохранённом извлечённом тексте.',{exact:false}).waitFor();A.equal(await missing.locator('.wk-match-option').count(),0);
  const location=await choose(4);await location.getByText('Это место в текущем файле, а не доказательство замечания.',{exact:false}).waitFor();
  await p.locator('#drawerClose').click();await open(txtId);const repeated=await choose(0);
  const originalText=repeated.locator('.wk-match-option').filter({hasText:'Учебный текст.txt'});A.equal(await originalText.count(),2);
  await originalText.filter({hasText:'строка 4'}).click();await p.waitForFunction(({textSource})=>{const ta=document.querySelector('#wkReader textarea.dv-ta');return ta&&ta.value===textSource&&ta.selectionStart===textSource.lastIndexOf('Результат расчёта')&&ta.value.slice(ta.selectionStart,ta.selectionEnd)==='Результат расчёта';},{textSource});
  await repeated.locator('.wk-match-option').filter({hasText:'Извлечённый текст, строка 2'}).click();await p.locator('#wkMatchContext mark').filter({hasText:'Результат расчёта'}).waitFor();
  if(process.env.PV_EVIDENCE_CAPTURES)await p.screenshot({path:path.join(process.env.PV_EVIDENCE_CAPTURES,'after-text-match.png'),animations:'disabled'});
  const unique=await choose(1);await unique.getByText('Дословный фрагмент найден.',{exact:false}).waitFor();
  await p.waitForFunction(()=>{const ta=document.querySelector('#wkReader textarea.dv-ta');return ta?.value.slice(ta.selectionStart,ta.selectionEnd)==='Уникальный дословный фрагмент ответа';});
  await p.locator('#drawerClose').click();await api('set_settings',{settings:{ui_language:'en'}});await p.reload();await p.locator('[data-view="works"]').click();await p.setViewportSize({width:390,height:720});await open(bookId);const eng=await choose(0);await eng.getByText('The quotation occurs more than once',{exact:false}).waitFor();A.ok(await eng.locator('.wk-match-list').evaluate(e=>e.scrollWidth<=e.clientWidth+1));
  A.deepEqual(await grades(),before,'navigating evidence changed a grade or audit verdict');A.deepEqual(fs.readFileSync(book),original);A.equal(fs.readFileSync(txt,'utf8'),textSource);A.deepEqual(errors,[]);A.ok(!requests.some(r=>/\/api\/(doc_save|open_path|open_url)$/.test(r)));
  console.log('PASS actual XLSX and text quotes: repeated, similar, missing, absent, source address vs claim, current cell and exact chosen occurrence, source edit fence, RU/EN mobile, no grade changes; local deterministic model only.');
 }finally{await browser?.close();await pool.close();if(model.listening)await new Promise(r=>model.close(r));fs.rmSync(tmp,{force:true,recursive:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
