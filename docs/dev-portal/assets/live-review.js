/* Each frame and its native crop refer to the same original screenshot. */
(() => {
  'use strict';
  const review = document.querySelector('#live-review.live-review');
  if (!review) return;
  const find = id => review.querySelector('#lr-' + id);
  const el = selector => review.querySelector(selector);
  const buttons = Array.from(review.querySelectorAll('[data-lr-page]'));
  const motion = matchMedia('(prefers-reduced-motion: reduce)');
  const narrow = matchMedia('(max-width:740px)');
  const cases = [
  {
    "file": "check.png",
    "wh": [
      1440,
      1100
    ],
    "crop": [
      910,
      675,
      510,
      110
    ],
    "native": [
      925,
      688,
      485,
      102
    ],
    "hot": [
      934,
      702,
      462,
      58
    ],
    "line": "",
    "screen": "Экран «Проверка»",
    "title": "Найдите работу для ручной проверки",
    "p": "В очереди учебной группы 101 у Тихона Абрамова (вариант 1) предложена оценка 5 и видна метка «На ручную проверку». Оценка ещё требует сверки преподавателя.",
    "hint": "Фильтр «На ручную проверку» помогает отобрать такие работы.",
    "alt": "Очередь восьми синтетических работ, первая строка Абрамова с оценкой 5 и меткой ручной проверки.",
    "next": "К учебному условию"
  },
  {
    "file": "docview.png",
    "wh": [
      1480,
      1040
    ],
    "crop": [
      590,
      300,
      520,
      110
    ],
    "native": [
      620,
      325,
      455,
      70
    ],
    "hot": [
      630,
      338,
      433,
      32
    ],
    "line": "M630 338H1063V369H630Z",
    "screen": "Отдельный пример: «ПР1 Скидки и проценты.docx»",
    "title": "Сверьте исходную ставку",
    "p": "В отдельном учебном задании варианта 1 цена 1 200 рублей, скидка 10%. Это пример проверки процента, а не файл сдачи Абрамова.",
    "hint": "Сумма скидки составит 120 ₽. Чужой процент нельзя использовать как подтверждённую цитату.",
    "alt": "Синтетический DOCX с таблицей варианта 1: 1 200 рублей и скидка 10 процентов.",
    "next": "К разбору"
  },
  {
    "file": "report-dark.png",
    "wh": [
      1520,
      1200
    ],
    "crop": [
      923,
      746,
      570,
      160
    ],
    "native": [
      950,
      778,
      541,
      125
    ],
    "hot": [
      963,
      794,
      523,
      100
    ],
    "line": "M958 790V897M958 790H975M958 897H975",
    "screen": "Карточка разбора · Абрамов Тихон",
    "title": "Сверьте замечание с файлом",
    "p": "В учебной карточке модель назвала скидку 45%, но в исходнике сдачи этой фразы нет. Evalvium отмечает «Цитата не подтверждена». Рубрика также неполная: 4/4, 3/3 и один критерий без балла.",
    "hint": "Неподтверждённая цитата не доказывает ошибку. Преподаватель проверяет исходник и полноту рубрики.",
    "alt": "Карточка рубрики: два оценённых критерия, третий без балла, предупреждение и неподтверждённая цитата.",
    "next": "К ведомости"
  },
  {
    "file": "report.png",
    "wh": [
      1520,
      1200
    ],
    "crop": [
      350,
      790,
      1114,
      192
    ],
    "native": [
      480,
      850,
      250,
      90
    ],
    "hot": [
      507,
      870,
      201,
      43
    ],
    "line": "M507 883H655V912H507Z",
    "screen": "Экран «Итоговая ведомость»",
    "title": "Проверьте строку в ведомости",
    "p": "В первой строке Тихона Абрамова предложена оценка 5. Отдельно стоит метка «На ручную проверку» и указано, что цитата не подтверждена. Метка не означает запись в журнал.",
    "hint": "В учебной ведомости восемь проверенных работ; среднее показанных оценок 4,38.",
    "alt": "Ведомость: Абрамов Тихон, вариант 1, оценка пять и флаг ручной проверки.",
    "next": "Вернуться к очереди"
  }
];
  const targetNames = [
    'Открыть учебный разбор', 'Посмотреть расчёт по условию',
    'Открыть исходную карточку целиком', 'Посмотреть разбор этой строки'
  ];
  const surface = find('surface'), frame = find('frame');
  const dialog = find('viewer'), run = find('run');
  const marker = el('.lr-markup'), mode = find('mode'), hot = find('hot');
  if (!surface || !frame || !dialog || !run || !mode || !hot || !marker || buttons.length !== cases.length) return;
  let index = 0, closeup = narrow.matches;
  let playing = !motion.matches, visible = false, timer = null, returnFocus;
  const runtimeAnimations = [], pageMeter = makeStageMeter(), pageMs = 9000;
  const stopCamera = () => {
    while (runtimeAnimations.length) runtimeAnimations.pop().cancel();
  };

  function updateTimer() {
    clearTimeout(timer);
    timer = null;
    pageMeter.clear();
    run.setAttribute('aria-pressed', String(playing));
    run.setAttribute('aria-label', motion.matches ? 'Следующий шаг' : playing ? 'Приостановить показ шагов' : 'Включить показ шагов');
    run.textContent = motion.matches ? 'Следующий шаг' : playing ? 'Пауза' : 'Автопоказ';
    if (playing && visible && !motion.matches && !document.hidden && !dialog.open) {
      timer = setTimeout(() => show(index + 1, false), pageMs);
      pageMeter.wait(buttons[index], pageMs);
    }
  }

  function draw(animateCamera = false) {
    stopCamera();
    const before = animateCamera && visible && !motion.matches ? frame.getBoundingClientRect() : null;
    review.dataset.step = String(index);
    review.dataset.detail = String(closeup);
    const c=cases[index], region=closeup?(narrow.matches?c.native:c.crop):[0,0,...c.wh];
    const apply=(box,r)=>{
      const [x,y,w,h]=r,[iw,ih]=c.wh;
      for(const [key,value] of Object.entries({"--lr-width":w+"px","--lr-ratio":w+"/"+h,"--lr-zoom":iw/w,"--lr-left":x/w,"--lr-top":y/w}))box.style.setProperty(key,String(value));
    };
    apply(find("imagebox"),region);const native=review.querySelector(".lr-native");if(native)apply(native,c.native);
    const [x,y,w,h]=region,[hx,hy,hw,hh]=c.hot;
    const left=Math.max(x,hx),top=Math.max(y,hy),right=Math.min(x+w,hx+hw),bottom=Math.min(y+h,hy+hh);
    hot.hidden=right<=left||bottom<=top;
    if(!hot.hidden)Object.assign(hot.style,{left:100*(left-x)/w+"%",top:100*(top-y)/h+"%",width:100*(right-left)/w+"%",height:100*(bottom-top)/h+"%"});
    hot.title = targetNames[index];
    hot.setAttribute('aria-label', targetNames[index]);
    mode.setAttribute('aria-pressed', String(closeup));
    mode.querySelector('span').textContent = closeup ? 'Обзор' : 'Крупнее';
    surface.classList.remove('lr-draw');
    if (!motion.matches && visible && !document.hidden) {
      void surface.offsetWidth;
      surface.classList.add('lr-draw');
    }
    if (before && typeof frame.animate === 'function') {
      const after = frame.getBoundingClientRect(), k = before.width / after.width;
      const dx = before.left - after.left, dy = before.top - after.top;
      if (Number.isFinite(k) && k > 0) {
        for (const node of [frame, marker]) {
          runtimeAnimations.push(node.animate([
            { transformOrigin: '0 0', transform: 'translate(' + dx + 'px, ' + dy + 'px) scale(' + k + ')' },
            { transformOrigin: '0 0', transform: 'none' }
          ], { duration: 620, easing: 'cubic-bezier(.16,.76,.22,1)' }));
        }
      }
    }
  }

  function show(n, manual = true) {
    if (manual) playing = false;
    index = (n + cases.length) % cases.length;
    const c = cases[index], src = 'assets/media/' + c.file;
    closeup = narrow.matches;
    buttons.forEach((b, i) => b.setAttribute('aria-pressed', String(i === index)));
    for (const image of [frame, find('crop')]) {
      image.src = src; image.width=c.wh[0];image.height=c.wh[1];
      image.alt = c.alt;
    }
    find('line').setAttribute('d', c.line);
    marker.setAttribute('viewBox', '0 0 ' + c.wh.join(' '));
    find('current').textContent = '0' + (index + 1);
    find('notetitle').textContent = c.title;
    find('prose').textContent = c.p;
    find('hint').textContent = c.hint;
    find('screentitle').textContent = c.screen;
    find('forward').firstChild.textContent = c.next + ' ';
    find('viewername').textContent = c.screen;
    draw();
    updateTimer();
  }

  function setOriginalSize(on) {
    dialog.classList.toggle('lr-original-size', on);
    find('real').setAttribute('aria-pressed', String(on));
    find('real').textContent = on ? 'По размеру окна' : 'Масштаб 1:1';
  }
  function openOriginal(trigger) {
    playing = false;
    updateTimer();
    const c = cases[index], url = 'assets/media/' + c.file;
    if (typeof dialog.showModal !== 'function') {
      window.location.assign(url);
      return;
    }
    find('full').src = url;
    find('full').alt = c.alt;
    setOriginalSize(false);
    returnFocus = trigger;
    dialog.showModal();
  }
  hot.addEventListener('click', () => {
    playing = false;
    updateTimer();
    if (index === 0 || index === 3) {
      show(2);
      buttons[2].focus({ preventScroll: true });
    } else if (index === 1) {
      find('math').scrollIntoView();
      find('seecondition').focus({ preventScroll: true });
    } else {
      openOriginal(hot);
    }
  });
  buttons.forEach((b, i) => b.addEventListener('click', () => show(i)));
  find('forward').addEventListener('click', () => show(index + 1));
  find('previous').addEventListener('click', () => show(index - 1));
  mode.addEventListener('click', () => {
    playing = false; closeup = !closeup; draw(true); updateTimer();
  });
  run.addEventListener('click', () => { if (motion.matches) { show(index + 1); return; } playing = !playing; updateTimer(); });
  find('real').addEventListener('click', () => setOriginalSize(!dialog.classList.contains('lr-original-size')));
  find('original').addEventListener('click', e => openOriginal(e.currentTarget));
  find('close').addEventListener('click', () => dialog.close());
  dialog.addEventListener('close', () => { returnFocus?.focus({ preventScroll: true }); updateTimer(); });
  find('seecondition').addEventListener('click', () => {
    show(1); review.scrollIntoView(); buttons[1].focus({ preventScroll: true });
  });
  document.addEventListener('visibilitychange', () => { if (document.hidden) stopCamera(); updateTimer(); });
  narrow.addEventListener('change', () => { closeup = narrow.matches; draw(); });
  motion.addEventListener('change', () => {
    if (motion.matches) { playing = false; stopCamera(); surface.classList.remove('lr-draw'); }
    updateTimer();
  });
  review.addEventListener('focusin', e => {
    if (e.target !== run && e.target.matches(':focus-visible') && playing) { playing = false; updateTimer(); }
  });
  if ('IntersectionObserver' in window) {
    new IntersectionObserver(entries => {
      const next = entries[0].isIntersecting;
      const entering = next && !visible;
      visible = next;
      if (!visible) stopCamera();
      else if (entering) draw();
      updateTimer();
    }, { threshold: .2 }).observe(surface);
  } else {
    playing = false;
  }
  review.dataset.enhanced = 'true';
  show(0, false);
})();
