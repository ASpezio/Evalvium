// Из списка работ: реальный импорт, doc_view, смена файлов и сохранение оценки.
// Подменяется только результат модели, никакие материалы ей не отправляются.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const os = require("node:os");

module.exports = async function checkEvidenceWorkspace(page,shots) {
  const temp = fs.mkdtempSync(path.join(os.tmpdir(),"pv-workspace-"));
  const text = path.join(temp,"Пример отчёта.txt");
  const access = path.join(temp,"Расчёт.accdb");
  const phrase = "Объём выборки составляет 50 наблюдений";
  const content = [phrase, "Первое повторение.", "Первое повторение.", "<span>Значение</span>"].join("\n");
  fs.writeFileSync(text,content);
  fs.writeFileSync(access,require("./access_fixture")());
  const size = page.viewportSize();
  const view = await page.evaluate(() => S.view);
  const docs = [];
  let id;
  const modify = async route => {
    const response = await route.fetch();
    const work = await response.json();
    work.source_paths = [access];
    work.outcome = {...work.outcome,status:"done",final_grade:4,llm:{
      summary:"Требуется пояснение.",
      tasks:[
        {n:"Слайды 1–3 (титульный, оглавление, обзор результатов)",status:"верно",comment:"Тема и автор указаны. В обзоре названы объём выборки и период наблюдений. Источники перечислены на следующем слайде."},
        {n:9,status:"частично",comment:"Размер выборки указан, но способ отбора не описан.",quotes:[{text:phrase,hallucinated:false}]},
        {n:10,status:"частично",comment:"В конце презентации сделан вывод, но нет ссылки на исходную таблицу."},
        {n:11,status:"верно",comment:"Переходы между разделами настроены."},
        {n:12,title:"Заметки",status:"верно",comment:"К четырём слайдам добавлены заметки докладчика."},
        {n:13,status:"не выполнено",comment:"Нет сведений о дате сбора данных."},
        {n:14,status:"не выполнено",comment:"Ссылка на приложение не подтверждена.",hallucinated:true,quotes:[{text:"Приложение с расчётами",hallucinated:true}]}
      ],
      rubric:[{name:"Методика",points:3,max:5,comment:"Обоснуйте размер выборки.",quote:phrase}],
      error_details:[
        {text:"Неясно: «Первое повторение»."},
        {text:"Цитата без опоры",quotes:[{text:"Объём выборки составляет 500 наблюдений",hallucinated:false}]},
        {text:"Отвергнутая цитата",quote:phrase,hallucinated:true},
        {text:"Разметка: «<span>Значение</span>»."},
        {text:"В форме «Заказы» проверьте поле.",hallucinated:true,quotes:[{text:"Заказы",hallucinated:true}]},
        {text:"В отчёте «Заказы» проверьте итог."},
        {text:"В форме «Выдумка» есть ошибка.",path:"/чужая/база.accdb"}
      ]
    }};
    await route.fulfill({response,json:work});
  };
  const doc = req => { if (req.url().endsWith("/api/doc_view")) docs.push(req.postDataJSON().path); };
  const why = async (label, expect) => {
    const row = page.locator(".wk-details li").filter({hasText:label});
    await row.locator("[data-proof]").click();
    await row.locator(".wk-source").filter({hasText:expect}).waitFor();
  };
  const originalQuote = async quote => {
    // TXT is a real readonly document viewer. A matching quotation must be
    // selected in the original file, not just painted in the saved snapshot.
    await page.waitForFunction(({quote,content})=>{
      const ta=document.querySelector("#wkReader textarea.dv-ta");
      if(!ta || ta!==document.activeElement || !ta.readOnly || ta.value!==content) return false;
      const start=content.indexOf(quote);
      return start>=0 && ta.selectionStart===start && ta.selectionEnd===start+quote.length;
    },{quote,content});
    assert.equal(await page.locator("#wkDoc").getAttribute("aria-pressed"),"true");
    assert.equal(await page.locator("#wkText").getAttribute("aria-pressed"),"false");
    assert.ok(await page.locator("#wkReader textarea.dv-ta").isVisible());
    assert.equal(await page.locator("#wkSnapshot").isVisible(),false);
    assert.equal(await page.locator("#wkNotice").isVisible(),false);
    assert.equal(await page.locator("#wkReader #dvEdit").count(),0);
    assert.equal(await page.locator("#wkSnapshot .criterion-mark").count(),0);
  };
  try {
    await page.emulateMedia({reducedMotion:"reduce"});
    id = await page.evaluate(async path => {
      S.state = await api("add_paths",{kind:"works",paths:[path],group:"Проба",free_check:true});
      return S.state.added_ids[0];
    },text);
    assert.ok(id);
    await page.route("**/api/work",modify);
    page.on("request",doc);
    await page.click('[data-view="works"]');
    await page.click(`tr[data-id="${id}"] .item-title`);
    await page.locator("#wkReader .dv-ta, #wkReader .dv-plain").first().waitFor();
    assert.equal(await page.locator(".wk-viewer #dvEdit").count(),0);
    assert.equal(await page.locator("#drawer").getAttribute("aria-hidden"),"false");
    assert.equal(await page.locator("#drawer .dv-veil").count(),0);
    const rows = page.locator(".wk-tasks .task-row");
    const numeric = rows.nth(1);
    const jump = numeric.getByRole("button",{name:"Показать в тексте",exact:true});
    const proof = numeric.getByRole("button",{name:"Почему так решил?",exact:true});
    assert.equal(await rows.count(),7);
    assert.deepEqual(await rows.locator(".task-status").allTextContents(),["верно","частично","частично","верно","верно","не выполнено","не выполнено"]);
    assert.equal(await numeric.locator(".task-title").textContent(),"9");
    assert.equal(await rows.nth(4).locator(".task-title").textContent(),"12 · Заметки");
    assert.equal(await numeric.locator(".task-comment button, button .task-comment").count(),0);
    assert.equal(await numeric.getByRole("button").count(),2);
    assert.equal(await rows.nth(3).getByRole("button").count(),0);
    assert.equal(await rows.last().locator(".to-mark").count(),0);
    await rows.last().getByText("Цитата не подтверждена",{exact:true}).waitFor();
    for (const width of [1380,920,650,390,320]) {
      await page.setViewportSize({width,height:750});
      const [a,b] = await page.locator(".wk-preview, .wk-review").evaluateAll(els=>els.map(e=>e.getBoundingClientRect().toJSON()));
      assert.ok(width>860 ? a.right<=b.left+1 : a.bottom<=b.top+1);
      assert.ok(b.right <= width && b.bottom <= 750);
      const overflow = await page.locator(".wk-bar,.wk-nav,.wk-details,.wk-tasks,.task-row").evaluateAll(nodes=>nodes.filter(n=>n.scrollWidth>n.clientWidth+1).map(n=>n.className));
      assert.deepEqual(overflow,[]);
      const [title,chip,comment]=await rows.first().locator(":scope > *").evaluateAll(els=>els.map(e=>e.getBoundingClientRect().toJSON()));
      assert(title.right<=chip.left+1 && comment.top>=title.bottom-1 && comment.width>=Math.min(190,b.width*.65),
        "Название и статус в первой строке; пояснение занимает ширину второй строки");
      const [idBox,statusBox,body,bar] = await numeric.locator(":scope > *").evaluateAll(els=>els.map(e=>e.getBoundingClientRect().toJSON()));
      assert.ok(body.width>=Math.min(160,b.width*.55));
      if ((await numeric.boundingBox()).width>=340) assert.ok(idBox.right<=body.left+1 && body.right<=statusBox.left+1);
      else assert.ok(body.top>=idBox.bottom-1 && body.top >= statusBox.bottom-1);
      const j=await jump.boundingBox(), k=await proof.boundingBox();
      if (j.width+k.width+13<=bar.width) assert.ok(Math.abs(j.y-k.y)<3,"Оба действия в одной строке");
      else assert.ok(k.y>=j.y+j.height-1,"Действия переносятся целиком");
      if(shots && (width===1380 || width===390)){
        fs.mkdirSync(shots,{recursive:true});
        await page.locator("h3[data-wk-remarks]").first().evaluate(e=>e.scrollIntoView({block:"start"}));
        await page.waitForFunction(()=>!document.querySelector("#toasts")?.childElementCount,{},{timeout:20000});
        await page.screenshot({path:path.join(shots,"review-"+width+".png")});
        if(width===1380) await page.locator(".wk-tasks").screenshot({path:path.join(shots,"tasks-detail.png")});
      }
    }
    await page.setViewportSize(size);
    // Отдельные кнопки, текст теперь можно выделять. Навигация осталась в той же сдаче.
    const comment = numeric.locator(".task-comment");
    const word = await comment.evaluate(el=>{
      const r=document.createRange(), start=el.firstChild;
      r.setStart(start,0); r.setEnd(start,6);
      const word=r.getBoundingClientRect(), box=el.getBoundingClientRect();
      return {x:word.x-box.x+word.width/2,y:word.y-box.y+word.height/2};
    });
    await comment.dblclick({position:word});
    assert.ok((await page.evaluate(()=>String(getSelection()))).trim().length>0,"Комментарий можно выделить");
    assert.equal(await proof.getAttribute("aria-expanded"),"false");
    assert.equal(await page.locator("#wdText mark.flash").count(),0);
    await jump.press("Enter");
    assert.equal(await page.locator("#wdText mark.flash").textContent(),phrase);
    await proof.press("Enter");
    await numeric.locator(".wk-source").filter({hasText:phrase}).waitFor();
    await originalQuote(phrase);
    assert.equal(await proof.getAttribute("aria-expanded"),"true");
    await proof.press("Enter");
    await numeric.locator(".wk-source").waitFor({state:"hidden"});
    await page.click('[data-wk-go="wkGrade"]');
    await page.fill("#ovrComment","Сверено");
    await page.click('[data-wk-go="wkCriteria"]');
    await page.locator(".rub-table [data-proof]").press("Enter");
    await page.locator(".rub-table .wk-source").filter({hasText:phrase}).waitFor();
    await originalQuote(phrase);
    await why("Неясно","несколько раз");
    const repeated=page.locator(".wk-details li").filter({hasText:"Неясно"});
    assert.equal(await repeated.locator(".wk-match-option").filter({hasText:"Пример отчёта.txt"}).count(),2);
    await repeated.locator(".wk-match-option").filter({hasText:"Пример отчёта.txt · строка 3"}).click();
    await page.waitForFunction(({content})=>{const ta=document.querySelector("#wkReader textarea.dv-ta");return ta&&ta.selectionStart===content.lastIndexOf("Первое повторение")&&ta.value.slice(ta.selectionStart,ta.selectionEnd)==="Первое повторение";},{content});
    await why("Цитата без опоры","Цитата не найдена");
    assert.equal(await page.locator(".wk-details li").filter({hasText:"Цитата без опоры"}).locator(".wk-match-option").count(),0);
    await why("Отвергнутая","Исходная проверка не подтвердила");
    await why("Разметка","<span>Значение</span>");
    assert.equal(await page.locator(".wk-source span span").count(),0);
    await why("В форме «Заказы»","Форма «Заказы»");
    await page.locator("#wkReader .db-object-title").filter({hasText:"Приём заказа"}).waitFor();
    assert.match(await page.locator(".wk-details li").filter({hasText:"В форме «Заказы»"}).innerText(),/цитата не прошла проверку/);
    await why("В отчёте","Отчёт «Заказы»");
    await page.locator("#wkReader .db-object-title").filter({hasText:"Итог за месяц"}).waitFor();
    await why("В форме «Выдумка»","Подтверждение не найдено");
    // Simulate an external change to the synthetic original after grading.
    // The historic extraction has one exact match, but the current original has
    // either two matches or none. Never give either a false exact location.
    const rubricProof = page.locator(".rub-table [data-proof]");
    try {
      for (const changed of [content+"\n"+phrase,content.replace(phrase,"Объём выборки составляет 17 наблюдений")]) {
        fs.writeFileSync(text,changed);
        await page.selectOption("#wkFile","1");
        await page.locator('#wkReader [data-db-tab="0"]').waitFor();
        if (await rubricProof.getAttribute("aria-expanded")==="true") await rubricProof.press("Enter");
        const from=docs.length;
        await rubricProof.press("Enter");
        await page.locator("#wkNotice").filter({hasText:"В оригинале точное место не установлено. Показан извлечённый текст."}).waitFor();
        const mark=page.locator("#wkSnapshot .criterion-mark");
        await mark.filter({hasText:phrase}).waitFor();
        assert.equal(await mark.count(),1);
        assert.equal(await mark.textContent(),phrase);
        assert.equal(await page.locator("#wkDoc").getAttribute("aria-pressed"),"false");
        assert.equal(await page.locator("#wkText").getAttribute("aria-pressed"),"true");
        assert.equal(await page.locator("#wkReader").isVisible(),false);
        // Verify a fresh real doc_view read and no arbitrary original selection.
        assert.ok(docs.slice(from).includes(text));
        const current=await page.locator("#wkReader textarea.dv-ta").evaluate(ta=>({
          value:ta.value,selected:ta.value.slice(ta.selectionStart,ta.selectionEnd)
        }));
        assert.equal(current.value,changed);
        assert.equal(current.selected,"");
        await rubricProof.press("Enter");
        await page.locator(".rub-table .wk-source").waitFor({state:"hidden"});
      }
    } finally { fs.writeFileSync(text,content); }
    // Move back through the Access preview so the restored original is read
    // afresh. The teacher's draft is unchanged throughout these lookups.
    await page.selectOption("#wkFile","1");
    await page.locator('#wkReader [data-db-tab="0"]').waitFor();
    await rubricProof.press("Enter");
    await originalQuote(phrase);
    assert.ok(docs.every(p => [text,access].includes(p)));
    assert.equal(await page.locator(".dv-veil").count(),0);
    assert.equal(await page.inputValue("#ovrComment"),"Сверено");
    await page.selectOption("#wkFile","0");
    await page.locator("#wkReader .dv-ta, #wkReader .dv-plain").first().waitFor();
    await page.click('[data-wk-go="wkGrade"]');
    await page.click('#ovr button[data-g="4"]');
    await page.click("#ovrSave");
    await page.locator("#drawer.on").waitFor({state:"detached"});
    await page.unroute("**/api/work",modify);
    const outcome = await page.evaluate(async id=>(await api("work",{id})).outcome,id);
    assert.equal(outcome.override_grade,4);
    assert.equal(outcome.override_comment,"Сверено");
    assert.equal(fs.readFileSync(text,"utf8"),content);
  } finally {
    page.off("request",doc);
    await page.unroute("**/api/work",modify);
    await page.setViewportSize(size);
    await page.emulateMedia({reducedMotion:null});
    await page.evaluate(async ({id,view})=>{
      closeDrawer();
      if (id) S.state=await api("remove",{kind:"works",id});
      go(view);
    },{id,view});
    fs.rmSync(temp,{recursive:true,force:true});
  }
};
