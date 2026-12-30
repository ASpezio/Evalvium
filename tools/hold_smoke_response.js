"use strict";
// Пауза между реальным запросом по нажатию и доставкой ответа в UI.
// Один постоянный перехватчик на страницу: автоудаление times:1 выключало
// перехват в Chromium одновременно со следующим запросом и могло оставить
// его приостановленным до таймаута, хотя приложение уже вызвало fetch.
const gates = new WeakMap();
module.exports = async function holdResponse(page, target, method) {
  const url = "**/api/" + method;
  let pending = gates.get(page);
  if (!pending) {
    pending = new Map();
    const state = pending;
    await page.route("**/api/**", async route => {
      const path = new URL(route.request().url()).pathname;
      const capture = state.get(path);
      if (!capture) return route.fallback();
      state.delete(path);
      capture(route);
    });
    gates.set(page, pending);
  }
  const path = "/api/" + method;
  if (pending.has(path)) throw Error("Запрос уже ожидает перехвата: " + method);
  const intercepted = new Promise(resolve => pending.set(path, resolve));
  const [route] = await Promise.all([intercepted, page.waitForRequest(url), page.click(target)]);
  const response = await route.fetch();
  return async (reply = {response}) => {
    const ready = page.waitForResponse(r => r.request() === route.request());
    await route.fulfill(reply);
    await (await ready).finished();
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  };
};
