// dir: golden/basic
// args: -f run.f -top tb_top -wave sim.fst
// Active Driver: A, the context menu, and a double-click on a row.

const lastMsg = () => qa("#msg-list .msg").at(-1);
const msgWith = (re) => qa("#msg-list .msg").filter((m) => re.test(q(".text", m).textContent)).at(-1);
const hlLine = () => Number(q("#source .ln.hl")?.dataset.line);
async function addPath(path) {
  const id = await invoke("signal_by_path", { path });
  await addSignals([id]);
  await until(() => st.tracks.some((t) => t.row.path === path && t.track.changes.length && !t.loading), `${path} loaded`);
  return st.tracks.findIndex((t) => t.row.path === path);
}
/// Times and shown values of a row's changes after 0.
const changesOf = (ti) => st.tracks[ti].track.changes.filter((c) => c.time > 0);

test("A on a state machine's state: the Cursor to the change, the source to the assignment", async () => {
  await until(() => st.info && qa("#tree .node").length > 2, "loaded");
  const ti = await addPath("tb_top.u_dut.state");
  const load = changesOf(ti).find((c) => c.text === "LOAD");
  assert(load, "a change to LOAD");
  // The Cursor a little after the change: the Active Driver is the change's.
  await setCursor(load.time + 3);
  clickWaveAt(load.time + 3, ti); // selects the row too
  await until(() => st.selected === st.tracks[ti].row.id, "selected");
  key("a");
  await until(() => st.cursor === load.time, `Cursor to ${load.time} (is ${st.cursor})`);
  await until(() => st.source?.scope_path === "tb_top.u_dut" && hlLine() === 33, `dut.sv:33 (is ${st.source?.scope_path}:${hlLine()})`);
  const m = msgWith(/^Active Driver of tb_top\.u_dut\.state = LOAD/);
  assert(m && /dut\.sv:33/.test(q(".text", m).textContent), "logged with its line");
  const its = qa(".msg-items .hit", m);
  eq(its.length, 5, "all five assignments listed");
  assert(/✔/.test(q(".k", its[0]).textContent) && /dut\.sv:33/.test(q(".tx", its[0]).textContent), "the match first");
  eq(its.filter((h) => /✘/.test(q(".k", h).textContent)).length, 4, "the others give another value");
});

test("two drivers give the value: listed in Messages to choose from", async () => {
  const ti = st.tracks.findIndex((t) => t.row.path === "tb_top.u_dut.state");
  const idle = changesOf(ti).find((c) => c.text === "IDLE");
  await setCursor(idle.time);
  selectSignal(st.tracks[ti].row.id, "wave");
  key("a");
  await until(() => msgWith(/state = IDLE .*2 drivers give this value/), "two drivers");
  assert(q("#wave-pane").classList.contains("messages"), "Messages shown");
  const m = msgWith(/state = IDLE/);
  const ok = qa(".msg-items .hit", m).filter((h) => /✔/.test(q(".k", h).textContent)).map((h) => q(".tx", h).textContent);
  eq(ok.length, 2, "two ✔");
  assert(ok.some((t) => /dut\.sv:29/.test(t)) && ok.some((t) => /dut\.sv:36/.test(t)), ok.join(" / "));
  click(qa(".msg-items .hit", m)[1]);
  await until(() => [29, 36].includes(hlLine()), "gone to the one clicked");
  click(q('#bottom-tabs .tab[data-tab="wave"]'));
});

test("the context menu has Active Driver; a double-click on a row runs it there", async () => {
  const ti = await addPath("tb_top.u_dut.g_stage[0].u_stage.dout");
  const ch = changesOf(ti).filter((c) => c.text !== "00");
  assert(ch.length >= 2, "dout changes");
  // Context menu on the row's name.
  await until(() => qa("#wave-names .row").length === st.tracks.length, "rows");
  const nameRow = qa("#wave-names .row")[ti];
  nameRow.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 }));
  const item = qa("#ctx-menu div").find((d) => /Active Driver/.test(d.textContent));
  assert(item && /A/.test(q(".key", item).textContent), "Active Driver, key A");
  await setCursor(ch[1].time);
  item.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
  await until(() => st.source?.scope_path === "tb_top.u_dut.g_stage[0].u_stage" && hlLine() === 9, `stage.sv:9 (is ${st.source?.scope_path}:${hlLine()})`);
  assert(/din \+ 1'b1 = /.test(qa(".msg-items .hit .pth", msgWith(/Active Driver of .*dout/)).map((e) => e.textContent).join("|")), "the right-hand side's value shown");
  // Double-click on the row, at the first change: the Cursor there.
  const c = q("#wave-canvas"), r = c.getBoundingClientRect();
  const x = r.left + ((ch[0].time + 1 - st.view.t0) / (st.view.t1 - st.view.t0)) * c.clientWidth;
  const y = r.top + ti * ROW_H + ROW_H / 2 - q("#wave-body").scrollTop;
  mouse(c, "dblclick", x, y);
  await until(() => st.cursor === ch[0].time, `Cursor to ${ch[0].time} (is ${st.cursor})`);
});
