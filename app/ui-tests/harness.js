// UI test harness, loaded with a test file into the running app (MUZIO_UI_TEST, scripts/ui-test.sh).
// It drives the real UI through DOM events and reports to the app, which exits with the result.
const T = { tests: [], log: [] };
function test(name, fn) { T.tests.push({ name, fn }); }
class Fail extends Error {}
function assert(cond, msg) { if (!cond) throw new Fail(msg); }
function eq(a, b, msg) {
  const [x, y] = [JSON.stringify(a), JSON.stringify(b)];
  if (x !== y) throw new Fail(`${msg}: got ${x}, expected ${y}`);
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
/// Waits until fn() is truthy, and returns its value.
async function until(fn, what, ms = 15000) {
  const end = Date.now() + ms;
  for (;;) {
    let v; try { v = await fn(); } catch { v = null; }
    if (v) return v;
    if (Date.now() > end) throw new Fail(`timed out waiting for ${what}`);
    await sleep(40);
  }
}
const q = (sel, root = document) => root.querySelector(sel);
const qa = (sel, root = document) => [...root.querySelectorAll(sel)];
/// The element under `sel` whose text is `text` (or starts with it, when `prefix`).
function byText(sel, text, prefix = false) {
  return qa(sel).find((e) => { const t = e.textContent.trim(); return prefix ? t.startsWith(text) : t === text; });
}
function center(el) { const r = el.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; }
function mouse(target, type, x, y, opts = {}) {
  target.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 0, view: window, ...opts }));
}
function click(el, opts = {}) {
  const [x, y] = center(el);
  mouse(el, "mousedown", x, y, opts); mouse(el, "mouseup", x, y, opts); mouse(el, "click", x, y, opts);
}
function dblclick(el) { click(el); const [x, y] = center(el); mouse(el, "dblclick", x, y, { detail: 2 }); }
/// Drags `el` and drops it on `onto`, moving in steps as a hand would.
async function dragTo(el, onto) {
  const [x0, y0] = center(el), [x1, y1] = center(onto);
  mouse(el, "mousedown", x0, y0);
  for (let i = 1; i <= 5; i++) { mouse(document, "mousemove", x0 + ((x1 - x0) * i) / 5, y0 + ((y1 - y0) * i) / 5); await sleep(10); }
  mouse(document.elementFromPoint(x1, y1) || onto, "mouseup", x1, y1);
  // The app ignores the click that ends a drag until its next timer tick; a window that is
  // covered (another app on top) gets its timers late.
  await until(() => !suppressClick, "the drag to finish");
}
function key(k, target = document.body, opts = {}) {
  target.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true, ...opts }));
}
/// Clicks the waveform canvas at time t (inside the view) on row `row`.
function clickWaveAt(t, row = 0) {
  const c = document.getElementById("wave-canvas"), r = c.getBoundingClientRect();
  const x = r.left + ((t - st.view.t0) / (st.view.t1 - st.view.t0)) * c.clientWidth;
  const y = r.top + row * ROW_H + ROW_H / 2 - q("#wave-body").scrollTop;
  mouse(c, "mousedown", x, y);
  mouse(c, "mouseup", x, y);
}
/// x of time t on the waveform canvas (client coordinates).
function waveX(t) {
  const c = document.getElementById("wave-canvas"), r = c.getBoundingClientRect();
  return r.left + ((t - st.view.t0) / (st.view.t1 - st.view.t0)) * c.clientWidth;
}
// The app's state, as tests read it.
// Rows' names without their arrow and ranges.
const rowText = (e) => (q(".nm", e) ?? e).firstChild.textContent.trim();
const waveNames = () => qa("#wave-names .row").map((e) => (e.classList.contains("group") ? e.textContent.trim() : rowText(e)));
const waveValues = () => qa("#wave-values .row").map((e) => e.textContent.trim());
const loaded = () => st.tracks.length > 0 && st.tracks.every((t) => !t.loading && t.track);
const idle = () => loaded() && !search;
const ann = (name) => st.ann.get(name);

async function runTests() {
  let passed = 0, failed = 0;
  for (const t of T.tests) {
    const t0 = performance.now();
    try {
      await t.fn();
      passed++;
      T.log.push(`ok    ${t.name} (${Math.round(performance.now() - t0)} ms)`);
    } catch (e) {
      failed++;
      T.log.push(`FAIL  ${t.name}: ${e instanceof Fail ? e.message : e?.stack || e}`);
    }
  }
  await window.__TAURI__.core.invoke("ui_test_report", { passed, failed, log: T.log });
}
