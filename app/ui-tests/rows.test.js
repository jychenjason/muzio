// dir: golden/basic
// args: -f run.f -top tb_top -wave sim.fst
// Waveform names without their hierarchy and their scroll bar; rows of the same signal; Source only.

const rowEl = (i) => q(`#wave-names .row[data-i="${i}"]`);
const sid = (p) => invoke("signal_by_path", { path: p });
async function fresh(ps) {
  await until(() => st.info && qa("#tree .node").length > 2, "loaded");
  st.tracks = []; st.selectedRows.clear();
  await addSignals(await invoke("signals_by_path", { paths: ps }));
  await until(loaded, "rows read");
}
const LONG = "tb_top.u_dut.g_stage[0].u_stage.dout";

test("the bottom pane's tabs: Messages, then Waveform", async () => {
  eq(qa("#bottom-tabs .tab").map((b) => b.dataset.tab), ["messages", "wave"]);
});

test("names without their hierarchy: shown shorter, dragged and gone to the same", async () => {
  await fresh(["tb_top.clk", LONG]);
  eq(waveNames(), ["tb_top.clk", LONG], "paths at first");
  click(q("#opt-wave-path"));
  await until(() => waveNames().join() === "clk,dout", `names alone (${waveNames()})`);
  eq(q("#names-scroll").hidden, true, "no scroll bar for short names");
  assert(rowEl(1).title.startsWith(LONG), "the path in the tooltip");
  await dragTo(rowEl(1), q("#source"));
  await until(() => st.source?.scope_path === "tb_top.u_dut.g_stage[0].u_stage", "dropped on the source: its declaration");
  const [x0, y0] = center(rowEl(1)), y1 = q("#wave-names").getBoundingClientRect().top + 1;
  mouse(rowEl(1), "mousedown", x0, y0);
  for (let k = 1; k <= 5; k++) { mouse(document, "mousemove", x0, y0 + ((y1 - y0) * k) / 5); await sleep(10); }
  mouse(document.elementFromPoint(x0, y1), "mouseup", x0, y1);
  await until(() => !suppressClick, "dropped");
  eq(waveNames(), ["dout", "clk"], "moved within the column");
  key("h");
  await until(() => waveNames()[0] === LONG, "H shows the hierarchy again");
  await invoke("save_rc", { dir: st.lastReq.cwd, values: { "wave.hierarchy": null } });
});

test("a scroll bar under the names shows the rest of a long one", async () => {
  await fresh(["tb_top.clk", LONG]);
  applySize("--names-w", 120);
  updateNamesScroll();
  const bar = q("#names-scroll");
  assert(!bar.hidden && !q("#wave-hscroll").hidden, "shown, also at Fit");
  assert(bar.scrollWidth > bar.clientWidth + 50, `room to scroll: ${bar.scrollWidth} in ${bar.clientWidth}`);
  const right = () => rowEl(1).querySelector(".nm").getBoundingClientRect().right;
  bar.scrollLeft = 1e6;
  await until(() => Math.abs(right() - (rowEl(1).getBoundingClientRect().right - 8)) < 3, `the name's end in view (${right()} vs ${rowEl(1).getBoundingClientRect().right})`);
  // It stays there when the rows are drawn again.
  renderWaveRows();
  assert(Math.abs(right() - (rowEl(1).getBoundingClientRect().right - 8)) < 3, "kept");
  resetSize("--names-w");
});

test("rows of the same signal are each their own: selected, removed and moved one by one", async () => {
  await fresh(["tb_top.clk", "tb_top.rst_n", "tb_top.clk", "tb_top.clk"]);
  click(rowEl(2));
  eq([...st.selectedRows], [2], "a click selects the one row");
  assert(!rowEl(0).classList.contains("selected"), "not the other");
  key("Delete");
  eq(waveNames(), ["tb_top.clk", "tb_top.rst_n", "tb_top.clk"], "one removed");
  clickWaveAt(50, 2);
  eq([...st.selectedRows], [2], "a click on its waves too");
  // Right-clicked, the menu's row is the selected one.
  const [x, y] = center(rowEl(0));
  mouse(rowEl(0), "contextmenu", x, y);
  eq([...st.selectedRows], [0], "a right-click selects its row");
  q("#ctx-menu").hidden = true;
  // Selected in the source, then Delete: one row goes.
  st.selectedRows.clear();
  selectSignal(await sid("tb_top.clk"), "rtl");
  eq([...st.selectedRows], [0], "one row for a signal selected in the source");
  key("Delete");
  eq(waveNames(), ["tb_top.rst_n", "tb_top.clk"], "the other stays");
});

test("Source only hides the bottom pane and brings it back as it was", async () => {
  await fresh(["tb_top.clk", "tb_top.rst_n"]);
  const h0 = q("#source").clientHeight;
  key("j", document.body, { ctrlKey: true });
  eq(q("#wave-pane").offsetHeight, 0, "hidden");
  assert(q("#source").clientHeight > h0 + 100, "the source takes its room");
  logMsg("look", { level: "warn", show: true });
  eq(q("#wave-pane").offsetHeight, 0, "a message does not bring it up");
  assert(/\(1\)/.test(q("#pane-show").textContent), "but is counted");
  await addSignal(await sid("tb_top.result"));
  click(q("#pane-show"));
  assert(q("#wave-pane").offsetHeight > 100 && !q("#wave-pane").classList.contains("messages"), "back, on the waveform");
  await until(() => waveNames().length === 3 && q("#wave-canvas").clientWidth > 100, "the rows");
  click(q("#pane-hide"));
  assert(sourceOnly(), "▾ hides it too");
  menuActs["tab-messages"]();
  assert(messagesShown() && !sourceOnly(), "View ▸ Messages shows it");
});
