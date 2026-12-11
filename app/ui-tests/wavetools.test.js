// dir: golden/basic
// args: -f run.f -top tb_top -wave sim.fst
// Waveform tools: Markers and their times, copying values, finding a row, Undo and Redo.

const statusText = () => q("#status-msg").textContent;
const paths = () => st.tracks.map((t) => t.row.path);
async function addPaths(ps) {
  const ids = [];
  for (const path of ps) ids.push(await invoke("signal_by_path", { path }));
  await addSignals(ids);
  await until(loaded, "rows read");
}
function rulerMenu(t) {
  const r = q("#ruler"), b = r.getBoundingClientRect();
  const x = b.left + ((t - st.view.t0) / (st.view.t1 - st.view.t0)) * r.clientWidth;
  r.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: x, clientY: b.top + 8 }));
  return qa("#ctx-menu div");
}
const menuItem = (re) => qa("#ctx-menu div").find((d) => re.test(d.textContent));
const pick = (re) => { const d = menuItem(re); assert(d, `menu item ${re}`); d.dispatchEvent(new MouseEvent("mousedown", { bubbles: true })); };

test("M adds a Marker at the Cursor; the readout gives the Cursor's time from the nearest", async () => {
  await until(() => st.info && qa("#tree .node").length > 2, "loaded");
  await addPaths(["tb_top.clk", "tb_top.u_dut.state", "tb_top.result"]);
  await setCursor(30);
  key("m");
  await setCursor(70);
  key("M");
  eq(st.markers, [30, 70], "two Markers, in time order");
  key("m");
  eq(st.markers, [30, 70], "a second one at the same time is not added");
  await setCursor(20);
  key("m");
  eq(st.markers, [20, 30, 70], "kept in time order: M1 is the earliest");
  await setCursor(66);
  drawWaves();
  assert(/Cursor − M3 = −4ps/.test(q("#cursor-info").textContent), q("#cursor-info").textContent);
  await setCursor(33);
  drawWaves();
  assert(/Cursor − M2 = \+3ps/.test(q("#cursor-info").textContent), q("#cursor-info").textContent);
});

test("the ruler's menu removes one Marker or all, and copies the Cursor time", async () => {
  const items = rulerMenu(70).map((d) => d.textContent);
  assert(items.some((t) => /Remove M3 \(70ps\)/.test(t)), items.join(" | "));
  assert(!rulerMenu(50).some((d) => /Remove M\d \(/.test(d.textContent)), "no Marker near 50: none to remove");
  rulerMenu(70);
  pick(/Remove M3/);
  eq(st.markers, [20, 30]);
  rulerMenu(50);
  pick(/Copy Cursor time/);
  await until(() => /Copied Cursor time: 33ps/.test(statusText()), `copied (${statusText()})`);
  rulerMenu(50);
  pick(/Remove all Markers/);
  eq(st.markers, []);
  key("z", document.body, { ctrlKey: true });
  await until(() => st.markers.length === 2, "Ctrl+Z brings them back");
  eq(st.markers, [20, 30]);
  key("z", document.body, { ctrlKey: true });
  await until(() => st.markers.length === 3, "and the one removed before");
  key("y", document.body, { ctrlKey: true });
  await until(() => st.markers.length === 2, "Ctrl+Y redoes");
});

test("Ctrl+C copies the selected rows' names and values at the Cursor", async () => {
  await setCursor(33);
  st.selectedRows = new Set([0, 1]);
  renderWaveRows();
  key("c", document.body, { ctrlKey: true });
  const want = `tb_top.clk = ${st.tracks[0].value}  tb_top.u_dut.state = ${st.tracks[1].value}`;
  await until(() => statusText() === `Copied 2 rows at 33ps: ${want}`, `copied (${statusText()})`);
  // The row's menu: the value alone.
  const row = qa("#wave-names .row")[1];
  row.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 }));
  pick(/^Copy value/);
  await until(() => statusText() === `Copied value: ${st.tracks[1].value}`, `value (${statusText()})`);
  // In a text field Ctrl+C is the field's.
  const before = statusText();
  key("c", q("#row-find"), { ctrlKey: true });
  await sleep(50);
  eq(statusText(), before, "not taken from a text field");
});

test("find row: the next match on Enter, the previous on Shift+Enter, * wildcards", async () => {
  await addPaths(["tb_top.u_dut.g_stage[0].u_stage.dout", "tb_top.u_dut.g_stage[1].u_stage.dout"]);
  st.selectedRows.clear();
  const f = q("#row-find");
  f.value = "dout";
  key("Enter", f);
  eq([...st.selectedRows], [3], "the first match");
  key("Enter", f);
  eq([...st.selectedRows], [4], "the next");
  key("Enter", f);
  eq([...st.selectedRows], [3], "wraps around");
  key("Enter", f, { shiftKey: true });
  eq([...st.selectedRows], [4], "Shift+Enter: back, wrapping");
  assert(/Row 2 of 2: tb_top\.u_dut\.g_stage\[1\]\.u_stage\.dout/.test(statusText()), statusText());
  f.value = "*.state";
  key("Enter", f);
  eq([...st.selectedRows], [1], "a wildcard on the whole path");
  eq(st.tracks[1].row.path, "tb_top.u_dut.state");
  f.value = "nothing_like_it";
  key("Enter", f);
  assert(/No row matches/.test(statusText()), statusText());
  eq([...st.selectedRows], [1], "the selection stays");
  f.value = "";
});

test("Delete then Ctrl+Z: the rows come back in place, selected, with their values", async () => {
  const before = paths();
  st.selectedRows = new Set([1, 3]);
  renderWaveRows();
  key("Delete");
  eq(paths(), before.filter((_, i) => i !== 1 && i !== 3));
  key("z", document.body, { ctrlKey: true });
  await until(() => paths().length === before.length && loaded(), "restored");
  eq(paths(), before, "in their places");
  eq([...st.selectedRows].sort(), [1, 3], "selected");
  eq(waveNames(), before, "shown");
  assert(st.tracks[1].track.changes.length > 3 && st.tracks[1].value, "with their data");
  key("z", document.body, { ctrlKey: true, shiftKey: true });
  await until(() => paths().length === before.length - 2, "Ctrl+Shift+Z redoes the removal");
  click(q("#btn-undo"));
  await until(() => paths().length === before.length, "the ↶ button undoes");
  // Undoing an add removes the rows it added.
  key("z", document.body, { ctrlKey: true });
  await until(() => paths().length === 3, `the two dout rows were the last add (${paths().length})`);
  assert(q("#btn-redo").disabled === false && q("#btn-undo").disabled === false, "both buttons on");
});

test("a row brought back is read again for the view of now", async () => {
  const t = st.tracks[2];
  st.selectedRows = new Set([2]);
  key("Delete");
  // Zoomed in while it was gone: the rows left are read for the new view, not this one.
  st.view = { t0: 40, t1: 80 };
  viewChanged();
  await until(loaded, "zoomed");
  key("z", document.body, { ctrlKey: true });
  await until(() => st.tracks[2] === t && loaded(), "back");
  eq(t.track.changes[0].time, 40, "its window starts at the view's start");
  click(q("#zoom-fit"));
  await until(loaded, "fit");
});

test("a click below the last row still sets the Cursor", async () => {
  const c = q("#wave-canvas"), body = q("#wave-body");
  assert(c.clientHeight >= body.clientHeight - 2, `the canvas fills the pane (${c.clientHeight} of ${body.clientHeight})`);
  const b = c.getBoundingClientRect(), y = b.top + st.tracks.length * 22 + 60;
  assert(y < b.bottom, "there is room below the rows");
  const x = b.left + ((100 - st.view.t0) / (st.view.t1 - st.view.t0)) * c.clientWidth;
  c.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, button: 0, clientX: x, clientY: y }));
  document.dispatchEvent(new MouseEvent("mouseup", { bubbles: true, clientX: x, clientY: y }));
  await until(() => Math.abs(st.cursor - 100) <= 2, `Cursor at 100 (${st.cursor})`);
  eq(body.scrollHeight <= body.clientHeight, true, "no scroll bar for a few rows");
});

test("a horizontal scroll bar under the waves, unless the whole file is in view", async () => {
  await until(() => st.info && qa("#tree .node").length > 2, "loaded");
  if (!st.tracks.length) await addPaths(["tb_top.clk"]);
  const bar = q("#hscroll-track"), thumb = q("#hscroll-thumb"), track = q("#hscroll-track");
  const end = st.info.end_time;
  q("#zoom-fit").click();
  await sleep(0);
  assert(bar.hidden, "hidden at Fit");
  st.view = { t0: 0, t1: end / 4 }; viewChanged();
  assert(!bar.hidden, "shown when zoomed in");
  const tr = track.getBoundingClientRect(), th = () => thumb.getBoundingClientRect();
  assert(Math.abs(th().width - tr.width / 4) < 2, `a quarter long: ${th().width} of ${tr.width}`);
  assert(Math.abs(th().left - tr.left) < 1, "at the start");
  assert(Math.abs(tr.left - q("#ruler").getBoundingClientRect().left) < 1, "under the time axis");
  // Dragging the thumb to the end shows the end; the span stays.
  let [x, y] = center(thumb);
  mouse(thumb, "mousedown", x, y);
  mouse(document, "mousemove", x + tr.width, y);
  mouse(document, "mouseup", x + tr.width, y);
  eq([st.view.t0, st.view.t1], [end - end / 4, end], "at the end, not past it");
  assert(Math.abs(th().right - tr.right) < 1, "the thumb at the right");
  // Half way back.
  [x, y] = center(thumb);
  mouse(thumb, "mousedown", x, y);
  mouse(document, "mousemove", x - (tr.width - th().width) / 2, y);
  mouse(document, "mouseup", x - (tr.width - th().width) / 2, y);
  assert(Math.abs(st.view.t0 - (end * 3) / 8) < end / 100, `the middle: ${st.view.t0}`);
  // A click beside the thumb: a page that way.
  const t0 = st.view.t0;
  mouse(track, "mousedown", tr.left + 2, y);
  assert(Math.abs(st.view.t0 - Math.max(0, t0 - (end / 4) * 0.9)) < 1e-6, `a page back: ${st.view.t0}`);
  track.dispatchEvent(new WheelEvent("wheel", { deltaY: 400, bubbles: true, cancelable: true }));
  assert(st.view.t0 > t0 - end / 4, "the wheel moves it on");
  q("#zoom-fit").click();
  await sleep(0);
  assert(bar.hidden, "hidden again at Fit");
});

test("a row's right-click menu stays inside the window, near its bottom and right edges too", async () => {
  await until(() => st.info && qa("#tree .node").length > 2, "loaded");
  if (!st.tracks.length) await addPaths(["tb_top.clk"]);
  const row = { dispatchEvent: (ev) => q("#wave-names .row").dispatchEvent(ev) }; // drawn again after each
  const inside = (where) => {
    const r = q("#ctx-menu").getBoundingClientRect();
    assert(!q("#ctx-menu").hidden, `${where}: shown`);
    assert(r.top >= 0 && r.left >= 0 && r.bottom <= innerHeight && r.right <= innerWidth,
      `${where}: ${r.left},${r.top}..${r.right},${r.bottom} in ${innerWidth}x${innerHeight}`);
    return r;
  };
  // Opened at the pointer where there is room.
  row.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 100, clientY: 100 }));
  let r = inside("top left");
  eq([r.left, r.top], [100, 100], "at the pointer");
  document.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
  // Near the bottom: it opens upward, its bottom at the pointer.
  row.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 100, clientY: innerHeight - 10 }));
  r = inside("bottom");
  assert(Math.abs(r.bottom - (innerHeight - 10)) < 1, `upward from the pointer (bottom ${r.bottom})`);
  eq(qa("#ctx-menu div").at(-1).getBoundingClientRect().bottom <= innerHeight, true, "its last item visible");
  document.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
  // Near the right edge: to the left of the pointer.
  row.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: innerWidth - 10, clientY: innerHeight - 10 }));
  r = inside("bottom right");
  assert(Math.abs(r.right - (innerWidth - 10)) < 1, `left of the pointer (right ${r.right})`);
  document.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
});
