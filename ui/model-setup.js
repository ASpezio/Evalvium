// Проверяет черновик подключения. Существующие профили и активная модель
// не меняются, пока преподаватель не нажмёт последнюю кнопку.
function openModelSetup({stay=false} = {}) {
  const profiles = {
    ollama: {name:"Ollama", url:"http://localhost:11434", help:uiTextModelSetup("Выберите установленную модель или скачайте рекомендованную для этого компьютера. Скачивание начинается только по вашей кнопке.","Choose an installed model or download one recommended for this computer. Nothing is downloaded until you click the button.")},
    openai: {name:"OpenAI", url:"https://api.openai.com/v1", help:uiTextModelSetup("Создайте ключ API в кабинете OpenAI. Потребуется доступ к API и выбранной модели. Подписка на чат не заменяет ключ.", "Create an API key in your OpenAI account. You need API access and access to the selected model. A chat subscription does not replace an API key.")},
    anthropic: {name:"Anthropic Claude", url:"https://api.anthropic.com", help:uiTextModelSetup("Создайте ключ в Claude Console. Нужен доступ к API и выбранной модели, а не только к приложению Claude.", "Create a key in Claude Console. You need access to the API and selected model, not just the Claude app.")}
  };
  let pulling=false, recommendedCtx=0;
  const md = simpleModal(uiTextModelSetup("Подключить нейросеть", "Connect an AI model"), '<div id="msPanel"></div>', {width:620,canDismiss:()=>!pulling});
  const box = md.el.querySelector("#msPanel"), one = s => box.querySelector(s);
  let kind = "ollama", model = "", key = "", url = "", modelList = [], step = 1, passed = false, token = 0;
  const id = "setup-" + crypto.randomUUID();
  const local = () => kind === "ollama";
  const draft = () => ({id,kind,name:profiles[kind].name,base_url:url,api_key:key,model,local:local(),structured:local(),temperature:0.1,max_tokens:3000,num_ctx:local()?recommendedCtx||8192:100000,timeout_s:local()?600:180});
  const btn = (id,label,primary=false) => '<button class="btn '+(primary?"primary":"")+'" type="button" id="'+id+'">'+label+'</button>';
  function draw() {
    ++token;
    box.innerHTML = `<div class="eyebrow">${uiTextModelSetup("Шаг", "Step")} `+step+` ${uiTextModelSetup("из 3", "of 3")}</div>`;
    if (step === 1) {
      box.insertAdjacentHTML("beforeend", `<h3>${uiTextModelSetup("Где будет работать модель?", "Where will the model run?")}</h3><div class="list">`+Object.entries(profiles).map(([k,p])=>'<button class="btn" type="button" data-profile="'+k+'">'+esc(p.name)+' · '+(k==="ollama"?uiTextModelSetup("этот компьютер", "this computer"):uiTextModelSetup("облако", "cloud"))+'</button>').join("")+`</div><p class="small muted">${uiTextModelSetup("Отмена оставит текущие подключения без изменений.", "Canceling keeps existing connections unchanged.")}</p>`);
      box.querySelectorAll("[data-profile]").forEach(b=>b.onclick=()=>{kind=b.dataset.profile;recommendedCtx=0;key="";url=profiles[kind].url;model="";modelList=[];passed=false;step=2;draw();});
    } else if (step === 2) {
      box.insertAdjacentHTML("beforeend", '<h3>'+esc(profiles[kind].name)+`${uiTextModelSetup(": подключение", ": connection")}</h3><p>`+esc(profiles[kind].help)+`</p><label class="field"><span>${uiTextModelSetup("Адрес API", "API URL")}</span><input id="msUrl" class="input" `+(local()?"":"readonly")+'></label>'+(local()?'':`<label class="field"><span>${uiTextModelSetup("Ключ API", "API key")}</span><input type="password" class="input" id="msKey" autocomplete="off" spellcheck="false"></label>`)+`<p class="small muted">${uiTextModelSetup("Запросит только список моделей. Файлы, фотографии и журнал не отправляются.", "Requests only the model list. No files, photos or gradebook data are sent.")}</p><div class="section-actions">`+btn("msBack",uiTextModelSetup("Назад", "Back"))+btn("msList",uiTextModelSetup("Получить модели", "Get models"),true)+'</div><p role="status" id="msStatus"></p>');
      one("#msUrl").value=url;if(!local())one("#msKey").value=key;
      if(local()){
        const panel=document.createElement("section");panel.className="fr-optional";panel.id="msHardware";
        one("#msStatus").after(panel);
        const address=one("#msUrl");
        OllamaOnboarding.mount(panel,{address,setBusy:busy=>{pulling=busy;if(!panel.isConnected)return;
          address.disabled=one("#msBack").disabled=one("#msList").disabled=busy;md.el.querySelector("[data-close]").disabled=busy;},
          ready:(names,tag,ctx)=>{modelList=names;model=tag;recommendedCtx=ctx;url=address.value.trim();passed=false;step=3;pulling=false;md.el.querySelector("[data-close]").disabled=false;draw();}});
      }
      one("#msList").onclick=async()=>{
        const status=one("#msStatus");key=one("#msKey")?.value.trim()||"";url=one("#msUrl").value.trim();
        if(local()){
          try { const u=new URL(url);if(!["http:","https:"].includes(u.protocol)||!["localhost","127.0.0.1","[::1]"].includes(u.hostname)||u.username||u.password||u.search||u.hash||u.pathname!=="/")throw Error();url=u.origin; }
          catch {status.textContent=uiTextModelSetup("Для локального профиля укажите адрес этого ПК и порт. Другой сервер можно добавить вручную.", "For a local profile, enter this computer’s address and port. Add other servers manually.");return;}
        } else {url=profiles[kind].url;if(!key){status.textContent=uiTextModelSetup("Введите ключ API.", "Enter an API key.");return;}}
        const t=++token;if(one("#msHardware"))one("#msHardware").inert=true;one("#msList").disabled=true;one("#msUrl").disabled=true;if(one("#msKey"))one("#msKey").disabled=true;status.textContent=uiTextModelSetup("Получаю список моделей…", "Getting model list…");
        try { const r=await api("list_models",{provider:draft()});if(t!==token||!md.el.isConnected)return;
          modelList=(r.models||[]).filter(n=>typeof n==="string"&&n.trim());if(!modelList.length)throw Error(local()?uiTextModelSetup("Список пуст. Скачайте рекомендованную модель ниже или установите модель в Ollama.", "The list is empty. Download the recommended model below or install a model in Ollama."):uiTextModelSetup("Нет доступных моделей. Проверьте права ключа.", "No models available. Check the key’s permissions."));
          model=modelList.includes(model)?model:modelList[0];step=3;passed=false;draw();
        } catch(e){if(t===token&&md.el.isConnected){status.textContent=String(e);if(one("#msHardware"))one("#msHardware").inert=false;one("#msList").disabled=false;one("#msUrl").disabled=false;if(one("#msKey"))one("#msKey").disabled=false;}}
      };
    } else {
      box.insertAdjacentHTML("beforeend", `<h3>${uiTextModelSetup("Пробный вопрос", "Test question")}</h3><label class="field"><span>${uiTextModelSetup("Доступные модели", "Available models")}</span><select id="msModel" class="input select">`+modelList.map(n=>'<option>'+esc(n)+'</option>').join("")+`</select></label><p class="small" id="msDestination"></p><p class="small muted">${uiTextModelSetup("Тест отправит только «Ответь одним словом по-русски: готов?». В облаке запрос может тарифицироваться. Тест проверяет ответ на текст, не распознавание фото.", "The test sends only “Ответь одним словом по-русски: готов?” (“Answer in one Russian word: ready?”). Cloud providers may charge for it. It tests a text response, not image recognition.")}</p><div class="section-actions">`+btn("msBack",uiTextModelSetup("Назад", "Back"))+btn("msTest",uiTextModelSetup("Проверить ответ", "Test response"))+btn("msSave",uiTextModelSetup("Сохранить как основную", "Save as primary"),true)+'</div><p role="status" id="msStatus"></p>');
      const select=one("#msModel"), status=one("#msStatus"), save=one("#msSave");select.value=model;save.disabled=!passed;
      const describe=()=>{one("#msDestination").textContent=local()?uiTextModelSetup("Адрес: ", "Address: ")+url+uiTextModelSetup(". Для работы без облака выберите установленную локальную модель, а не облачную модель Ollama.", ". To avoid the cloud, choose an installed local model rather than an Ollama cloud model."):uiTextModelSetup("Адресат: ", "Recipient: ")+url+uiTextModelSetup(". При проверке работ материалы будут передаваться этому провайдеру по действующим настройкам приватности.", ". Submissions will be sent to this provider according to the current privacy settings.");};
      describe();select.onchange=()=>{if(model!==select.value)recommendedCtx=0;model=select.value;passed=false;save.disabled=true;status.textContent="";describe();};
      one("#msTest").onclick=async()=>{const t=++token;const test=one("#msTest");passed=false;save.disabled=true;test.disabled=select.disabled=true;status.textContent=uiTextModelSetup("Жду ответ модели…", "Waiting for model response…");
        try {const r=await api("test_provider",{provider:draft()});if(t!==token||!md.el.isConnected)return;passed=r.ok===true;status.textContent=passed?uiTextModelSetup("Ответ модели: ", "Model response: ")+r.reply:String(r.error||uiTextModelSetup("Модель не ответила.", "The model did not respond."));save.disabled=!passed;}
        catch(e){if(t===token&&md.el.isConnected)status.textContent=String(e);}
        finally{if(t===token&&md.el.isConnected)test.disabled=select.disabled=false;}
      };
      save.onclick=async()=>{if(!passed||save.disabled)return;save.disabled=true;
        const p=draft();const ok=await saveSettings({providers:[...(settings().providers||[]),p],active_provider:p.id});key="";p.api_key="";
        if(ok){md.close();if(!stay)go("model");toast(uiTextModelSetup("Основная модель: ", "Primary model: ")+model);}else {passed=false;step=2;draw();one("#msStatus").textContent=uiTextModelSetup("Не удалось сохранить. Проверьте подключение ещё раз.", "Could not save. Check the connection again.");}
      };
    }
    const back=one("#msBack");if(back)back.onclick=()=>{if(step===2)key="";step--;passed=false;draw();};
  }
  draw();
}

/** Translate authored UI text only. Standalone module consumers default to Russian.
 * @param {string} ru @param {string} en */
function uiTextModelSetup(ru,en){return typeof PVI18n === "undefined" ? ru : PVI18n.t(ru,en);}
