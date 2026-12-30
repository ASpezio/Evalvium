// Журнал MCP: фильтры сохраняются между переходами; источник событий остаётся в оболочке.
/** @typedef {{kind:"log",line:string}|{kind:"mcp",tag:string,dir:string,msg:string,len:number}} Entry */
/** @param {{
 * entries:()=>Entry[], clear:()=>void, guard:(node:HTMLElement,title:string)=>boolean, renderSpeed:()=>void,
 * checkingText:(ru:string,en:string)=>string, esc:(s:string)=>string, renderHTML:(el:HTMLElement,html:()=>string)=>void,
 * icons:{down:string,copy:string}, copyText:(text:string)=>Promise<boolean>, toast:(text:string,kind?:string)=>void,
 * save:(name:string,body:string)=>Promise<void>
 * }} ctx */
export function createMcpLog({entries,clear,guard,renderSpeed,checkingText,esc,renderHTML,icons,copyText,toast,save}) {
  const ML = { filter: "all", q: "", work: "", follow: true };
  /** @param {HTMLElement} v */
  function show(v) {
    if (guard(v,checkingText("Журнал MCP", "MCP log"))) return;
    const tags = [...new Set(entries().flatMap(m => m.kind === "mcp" && m.tag ? [m.tag] : []))];
    renderHTML(v, () => `
      <div class="page-head"><div>
        <h1 class="page-title">${checkingText("Журнал MCP", "MCP log")}</h1>
        <p class="page-lead">${checkingText("Всё, что проверяющая модель запрашивала у приложения и что получала в ответ (JSON-RPC), и служебные сообщения проверки. Пригодится, если оценка кажется странной: видно, какой текст и условие получила модель.", "Requests sent to the app by the grading model, JSON-RPC responses and grading events. Use this log to see how MCP tools were called.")}</p>
      </div><div class="head-actions">
        <button class="btn" id="mlCopy">${icons.copy}${checkingText("Копировать", "Copy")}</button>
        <button class="btn" id="mlSave">${icons.down}${checkingText("Сохранить в файл", "Save to file")}</button>
        <button class="btn ghost" id="mlClear">${checkingText("Очистить", "Clear")}</button>
      </div></div>
      <div class="ml-top">
        <div class="card pad" id="mlSpeed"></div>
        <div class="card pad ml-stats" id="mlStats"></div>
      </div>
      <div class="ml-bar">
        <div class="seg" role="tablist">${[["all", checkingText("Всё", "All")], ["mcp", checkingText("Запросы MCP", "MCP requests")], ["log", checkingText("Сообщения", "Messages")], ["err", checkingText("Ошибки", "Errors")]].map(([k, t]) => `<button class="${ML.filter === k ? "on" : ""}" data-mlf="${k}">${t}</button>`).join("")}</div>
        <input class="input" id="mlQ" placeholder="${checkingText("Поиск по журналу", "Search log")}" value="${esc(ML.q)}" style="max-width:260px">
        ${tags.length > 1 ? `<select class="select input" id="mlTag" style="max-width:200px"><option value="">${checkingText("все потоки", "All streams")}</option>${tags.map((t) => `<option ${ML.work === t ? "selected" : ""}>${esc(t)}</option>`).join("")}</select>` : ""}
        <label class="switch sm"><input type="checkbox" id="mlFollow" ${ML.follow ? "checked" : ""}><span class="track"></span><span class="lbl">${checkingText("Прокручивать к новым", "Follow new entries")}</span></label>
      </div>
      <div class="console tall" id="console"></div>`);
    renderSpeed();
    renderConsole();
    const filters = v.querySelectorAll("button[data-mlf]");
    for (const button of Array.from(filters)) {
      button.addEventListener("click", () => {
        ML.filter = button.getAttribute("data-mlf") || "all";
        filters.forEach(x => x.classList.toggle("on", x === button));
        renderConsole();
      });
    }
    const q = v.querySelector("#mlQ");
    if (q instanceof HTMLInputElement) q.oninput = () => { ML.q = q.value.trim().toLowerCase(); renderConsole(); };
    const stream = v.querySelector("#mlTag");
    if (stream instanceof HTMLSelectElement) stream.onchange = () => { ML.work = stream.value; renderConsole(); };
    const follow = v.querySelector("#mlFollow");
    if (follow instanceof HTMLInputElement) follow.onchange = () => { ML.follow = follow.checked; };
    const plain = () => mlFiltered().map((m) => m.kind === "log" ? `• ${m.line}` : `[${m.tag}] ${m.dir === "→" ? checkingText("клиент →", "client →") : checkingText("← сервер", "← server")} ${m.msg}`).join("\n");
    v.querySelector("#mlCopy")?.addEventListener("click", async () => { if (await copyText(plain())) toast(checkingText("Журнал скопирован", "Log copied")); });
    v.querySelector("#mlSave")?.addEventListener("click", async () => {
      try { await save(checkingText("Журнал_MCP_", "MCP_log_") + new Date().toISOString().slice(0, 10) + ".txt", plain()); }
      catch (e) { toast(String(e), "err"); }
    });
    v.querySelector("#mlClear")?.addEventListener("click", () => {
      clear(); renderConsole(); renderSpeed(); toast(checkingText("Журнал очищен", "Log cleared"));
    });
  }
  /** @param {Entry} m */
  const isErrLine = (m) => m.kind === "log" ? /ошибк|не удалось|не смогл|не отвеча|сбой|failed/i.test(m.line || "") : /"isError"\s*:\s*true|"error"\s*:\s*\{/.test(m.msg || "");
  const errorCount = () => entries().filter(isErrLine).length;
  function mlFiltered() {
    return entries().filter((m) => {
      if (ML.filter === "mcp" && m.kind !== "mcp") return false;
      if (ML.filter === "log" && m.kind !== "log") return false;
      if (ML.filter === "err" && !isErrLine(m)) return false;
      if (ML.work && m.kind === "mcp" && m.tag !== ML.work) return false;
      if (ML.q && !(m.kind === "log" ? m.line : `${m.tag} ${m.msg}`).toLowerCase().includes(ML.q)) return false;
      return true;
    });
  }
  function renderMlStats() {
    const el = document.getElementById("mlStats");
    if (!el) return;
    const mcp = entries().filter((m) => m.kind === "mcp");
    const calls = mcp.filter((m) => m.dir === "→");
    /** @type {Record<string,number>} */
    const tools = Object.create(null);
    for (const m of calls) { const t = (String(m.msg).match(/"name"\s*:\s*"([a-z_]+)"/) || [])[1]; if (t) tools[t] = (tools[t] || 0) + 1; }
    const top = Object.entries(tools).sort((a, b) => b[1] - a[1]).slice(0, 6);
    renderHTML(el, () => `<b>${checkingText("Сводка", "Summary")}</b><div class="ml-nums"><span><b>${calls.length}</b> ${checkingText("запросов", "requests")}</span><span><b>${errorCount()}</b> ${checkingText("ошибок", "errors")}</span><span><b>${entries().filter((m) => m.kind === "log").length}</b> ${checkingText("сообщений", "messages")}</span></div>
      ${top.length ? `<div class="ml-tools">${top.map(([t, n]) => `<span class="chip"><code>${esc(t)}</code> ×${n}</span>`).join("")}</div>` : ""}`);
  }

  function renderConsole() {
    renderMlStats();
    const c = document.getElementById("console");
    if (!c) return;
    const list = mlFiltered();
    renderHTML(c, () => list.slice(-400).map(consoleLine).join("") || `<div class="ln tag">${entries().length ? checkingText("Ничего не найдено — измените фильтр.", "No results. Try a different filter.") : checkingText("Здесь появятся сообщения MCP во время проверки.", "MCP messages will appear here during grading.")}</div>`);
    if (ML.follow) c.scrollTop = c.scrollHeight;
  }
  /** @param {Entry} m */
  function consoleLine(m) {
    if (m.kind === "log") return `<div class="ln lg">• ${esc(m.line)}</div>`;
    return `<div class="ln ${m.dir === "→" ? "out" : "in"}"><span class="tag">[${esc(m.tag)}] ${m.dir === "→" ? checkingText("клиент →", "client →") : checkingText("← сервер", "← server")}</span> ${esc(m.msg)}${m.len > 600 ? ` <span class="tag">…(${m.len} ${checkingText("байт)", "bytes)")}</span>` : ""}</div>`;
  }
  return { show, refresh: renderConsole, errorCount };
}
