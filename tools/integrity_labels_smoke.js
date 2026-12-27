"use strict";
// Real profile, files, local Rust IPC and browser. No model or external requests.
const A=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),os=require('node:os');
const {chromium}=require('playwright'),pool=require('./audit_smoke_server')(),{prepare}=require('./prepare_edition_ui');
const tmp=fs.mkdtempSync(path.join(os.tmpdir(),'evalvium-integrity-labels-'));
(async()=>{
 let browser;
 try {
  const profile=path.join(tmp,'profile'),s=await pool.server(profile),group='Synthetic integrity cohort';
  await s.api('set_settings',{settings:{onboarded:true,ui_language:'ru',sound:false,animations:false,updates:{mode:'manual'},look_style:'precision',theme:'precision-light'}});
  const copyText='Distinct synthetic exercise: willow quarry raindrop pasture marble notebook candle orchard river telescope glacier lantern workshop planet triangle copper bridge garden microscope island potato butterfly';
  const aiText='Как языковая модель, отмечаю искусственный пример: ласточка берёза песчинка звезда лес туман рассвет ледник поляна линейка окружность';
  const bothText='Как языковая модель, читаю учебный пример: весенний дождь стеклянная ваза оранжевый лист прозрачный кристалл деревянная рама серебряная ложка голубая птица синяя ручка';
  const input={'CopyA.txt':copyText,'CopyB.txt':copyText,'AIOnly.txt':aiText,'BothA.txt':bothText,'BothB.txt':bothText,'Independent.txt':'Unique classroom fixture pine satellite beach bakery compass drum olive ridge kitten tile squid leather pot cloud mist pebble flag oak chair'};
  const paths=Object.entries(input).map(([name,value])=>{const f=path.join(tmp,name);fs.writeFileSync(f,value);return f;});
  const state0=await s.api('add_paths',{kind:'works',paths,group,free_check:true});
  const ids=new Map(state0.works.map(w=>[w.name,w.id]));A.equal(ids.size,6);
  const state=()=>s.api('state'),work=async n=>s.api('work',{id:ids.get(n)});
  const gradeState=async()=>Object.fromEntries((await state()).works.map(w=>[w.id,[w.outcome.final_grade,w.outcome.violation]]));
  const initial=await gradeState();
  A.ok((await work('AIOnly.txt')).ai_observations>0,'actual AI observation absent');
  A.equal((await work('CopyA.txt')).ai_observations,0,'copy falsely classified as AI');
  A.ok((await state()).plag.some(p=>[p.a,p.b].includes(ids.get('CopyA.txt'))&&[p.a,p.b].includes(ids.get('CopyB.txt'))));
  browser=await chromium.launch({executablePath:process.env.CHROMIUM||undefined});
  const p=await browser.newPage({viewport:{width:1250,height:850},reducedMotion:'reduce'}),errors=[],requests=[];
  p.on('pageerror',e=>errors.push(String(e)));p.on('request',r=>requests.push(new URL(r.url()).pathname));
  p.setDefaultTimeout(20000);
  const go=async view=>{await p.locator(`[data-view="${view}"]`).click();await p.locator(view==='journal'?'#jBody .jt':'#view .table tbody tr').first().waitFor();};
  const row=name=>p.locator(`tr.row[data-id="${ids.get(name)}"]`);
  const names=async()=>p.locator('#view tr.row').evaluateAll(rows=>rows.map(r=>r.dataset.id).sort());
  const expected=(...n)=>n.map(x=>ids.get(x)).sort();
  const choose=async(view,key,expectedIds)=>{const a=view==='report'?'f':'ws';await p.locator(`[data-${a}="${key}"]`).click();await p.waitForFunction(({a,key,expectedIds})=>document.querySelector(`[data-${a}="${key}"]`)?.getAttribute('aria-pressed')==='true'&&JSON.stringify(Array.from(document.querySelectorAll('#view tr.row'),r=>r.dataset.id).sort())===JSON.stringify(expectedIds),{a,key,expectedIds});};
  await p.goto(s.base);await go('works');
  for(const view of ['works','report']){
   if(view==='report')await go(view);
   A.equal(await row('BothA.txt').locator('.integrity-badge').count(),2);
   A.equal(await row('Independent.txt').locator('.integrity-badge').count(),0);
   A.match(await row('CopyA.txt').locator('.integrity-copy').innerText(),/сходство.*100%/u);
   A.match(await row('AIOnly.txt').locator('.integrity-ai').innerText(),/ИИ.*признаки/u);
   await choose(view,'integrity-ai',expected('AIOnly.txt','BothA.txt','BothB.txt'));
   await choose(view,'integrity-copy',expected('CopyA.txt','CopyB.txt','BothA.txt','BothB.txt'));
   await choose(view,'integrity-review',expected('CopyA.txt','CopyB.txt','AIOnly.txt','BothA.txt','BothB.txt'));
   await choose(view,'all',expected(...Object.keys(input)));
  }
  A.deepEqual(await gradeState(),initial,'display filters changed persisted grading');
  const preset={name:'Synthetic copying filter',view:'report',group:'',set:'',q:'',status:'integrity-copy',issue:'',tags:[]};
  A.ok((await s.api('review_preset',{action:'add',preset})).review_presets.some(x=>x.name===preset.name&&x.status===preset.status));
  await A.rejects(s.api('review_preset',{action:'add',preset:{...preset,name:'Invalid filter',status:'unknown-integrity-status'}}));
  // Direct badge navigation and actual teacher confirmation preserve an explicitly selected grade.
  await row('CopyA.txt').locator('button.integrity-copy').click();
  await p.locator('#drawer.on #wkIntegrityEvidence').waitFor();
  await p.locator('#drawer.on [data-cmp]').first().waitFor();
  await p.waitForFunction(()=>document.activeElement?.id==='wkIntegrityEvidence');
  await p.locator('#ovr [data-g="4"]').click();await p.locator('#ovrViol [data-v="plagiarism"]').click();await p.locator('#ovrSave').click();
  await p.waitForFunction(()=>!document.querySelector('#drawer').classList.contains('on'));
  A.equal((await work('CopyA.txt')).outcome.final_grade,4);A.equal((await work('CopyA.txt')).outcome.override_violation,'plagiarism');
  await row('CopyA.txt').locator('.integrity-copy.status-confirmed').waitFor();
  A.equal(await row('CopyB.txt').locator('.integrity-copy.status-confirmed').count(),0,'peer must not inherit teacher decision');
  await choose('report','integrity-confirmed',expected('CopyA.txt'));
  await choose('report','all',expected(...Object.keys(input)));
  // Explicit clearing is not a negative prediction and remains visible separately.
  await row('CopyB.txt').locator('button.integrity-copy').click();await p.locator('#drawer.on #ovrViol').waitFor();
  await p.locator('#ovr [data-g="5"]').click();await p.locator('#ovrViol [data-v="none"]').click();await p.locator('#ovrSave').click();
  await p.waitForFunction(()=>!document.querySelector('#drawer').classList.contains('on'));
  await row('CopyB.txt').locator('.integrity-copy.status-cleared').waitFor();
  await choose('report','integrity-resolved',expected('CopyB.txt'));
  await choose('report','integrity-copy',expected('CopyA.txt','BothA.txt','BothB.txt'));
  await choose('report','all',expected(...Object.keys(input)));
  // A raw model claim or an unrelated author/injection observation is never a confirmed violation.
  const edge=await p.evaluate(()=>[
   IntegrityLabels.work({evidence_count:3,scan:{evidence:[{kind:'author'},{kind:'injection'}]},outcome:{}}),
   IntegrityLabels.work({outcome:{llm:{ai_detected:true}}}),
   IntegrityLabels.work({outcome:{ai_decision:'keep',llm:{ai_detected:true}}}),
   IntegrityLabels.work({outcome:{auto_violation:'plagiarism'}}),
   IntegrityLabels.work({assignment_text_observations:2,scan:{evidence:[{kind:'leak'},{kind:'hidden_copy'}]},outcome:{ai_suspect:{content_grade:4,signs:[{}]}}}),
   IntegrityLabels.work({outcome:{ai_decision:'two',auto_violation:'ai'}})
  ]);
  A.deepEqual(edge,[[],[{kind:'ai',state:'unverified'}],[{kind:'ai',state:'content'}],[{kind:'copy',state:'recorded',percent:null}],[{kind:'task',state:'task_text'}],[{kind:'ai',state:'teacher_two'}]]);
  // Exercise all built-in color/style combinations on actual rendered badges.
  const colors=await p.evaluate(()=>{
   const rgb=x=>x.match(/[\d.]+/g).slice(0,3).map(Number),lum=c=>c.map(x=>x/255).map(x=>x<=.04045?x/12.92:((x+.055)/1.055)**2.4).reduce((a,v,i)=>a+v*[.2126,.7152,.0722][i],0);
   let min=Infinity,n=0;for(const style of STYLES)for(const theme of (style.palette?THEMES:[THEMES[0]])){
    applyTheme(theme.id,style.id);
    for(const el of document.querySelectorAll('.integrity-badge,.integrity-filter')){const cs=getComputedStyle(el),f=lum(rgb(cs.color)),b=lum(rgb(cs.backgroundColor));min=Math.min(min,(Math.max(f,b)+.05)/(Math.min(f,b)+.05));}
    n++;
   }return {min,n};
  });
  A.ok(colors.min>=4.5,`contrast ${colors.min}`);
  await s.api('set_settings',{settings:{ui_language:'en',theme:'precision-dark'}});await p.reload();await go('report');
  await row('CopyA.txt').locator('.integrity-copy.status-confirmed').waitFor();A.match(await row('CopyA.txt').locator('.integrity-copy').innerText(),/confirmed by instructor/);
  await p.setViewportSize({width:360,height:720});await choose('report','integrity-ai',expected('AIOnly.txt','BothA.txt','BothB.txt'));
  A.match(await row('AIOnly.txt').locator('.integrity-ai').innerText(),/indicators/);
  A.ok(await p.locator('.integrity-filter-row').evaluate(el=>el.scrollWidth<=el.clientWidth+1),'mobile filter overflow');
  // Journal is independent: recorded flags and mere comment mentions remain distinct; mixed never counts as both.
  const students=['Synthetic AI','Synthetic Copy','Synthetic Mixed','Synthetic Clear'];
  await s.api('journal_roster',{group,names:students});
  for(const [student,violation,comment] of [[students[0],'ai',''],[students[1],'','Работа списана'],[students[2],'mixed',''],[students[3],'','ИИ не обнаружен']]){
   await s.api('journal_set',{group,student,code:'PR1',grade:4,violation,comment});
  }
  const journalBefore=await s.api('journal');await p.reload();await go('journal');
  await p.locator('#jwFilter').selectOption('integrity-ai');A.equal(await p.locator('.jt tbody tr:visible').count(),1);
  await p.locator('#jwFilter').selectOption('integrity-copy');A.equal(await p.locator('.jt tbody tr:visible').count(),1);
  await p.locator('.jt tbody tr:visible .integrity-copy.status-mentioned').waitFor();
  await p.locator('#jwFilter').selectOption('integrity-mixed');A.equal(await p.locator('.jt tbody tr:visible').count(),1);
  await p.locator('.jt tbody tr:visible .integrity-mixed.status-recorded').waitFor();
  A.deepEqual(await s.api('journal'),journalBefore,'journal display filter changed data');
  A.deepEqual(errors,[]);A.ok(!requests.some(x=>/\/api\/(start_check|chat_send|local_pull|test_provider)$/.test(x)));
  for(const edition of ['checking','journal']){const dist=path.join(tmp,edition);prepare(edition,dist);const js=fs.readFileSync(path.join(dist,'integrity-labels.js'),'utf8');A.equal(js.includes('function journalStudent'),edition==='journal');A.equal(js.includes('function work(w,'),edition==='checking');}
  console.log(`PASS: distinct AI/copy evidence for both peers, combined flags, five filters, explicit teacher confirmation/clearing, unverified model and independent sources, real RU/EN journal, mobile, ${colors.n} style/theme combinations contrast ${colors.min.toFixed(2)}, edition trimming; no automatic grading.`);
 } finally {await browser?.close();await pool.close();fs.rmSync(tmp,{force:true,recursive:true});}
})().catch(err=>{console.error(err);process.exitCode=1;});
