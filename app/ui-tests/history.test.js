// dir: golden/basic
// args: -f run.f -top tb_top -wave sim.fst
// Back and forward through the places the source showed.

const where = () => `${st.source.scope_path}:${hlLineNo() ?? ""}`;

test("back and forward while tracing", async () => {
  await until(() => st.source && qa("#tree .node").length > 2, "loaded");
  assert(q("#nav-back").disabled && q("#nav-fwd").disabled, "nowhere to go at first");
  const start = where();
  const places = [start];
  const go = async (p, role) => { await runTrace(await invoke("signal_by_path", { path: p }), role); await sleep(150); q("#trace-list .hit").click(); await sleep(300); };
  await jumpToSignal(await invoke("signal_by_path", { path: "tb_top.result" }));
  places.push(where());
  await go("tb_top.result", "driver");
  places.push(where());
  goToLine(2);
  places.push(where());
  assert(new Set(places).size === places.length, `all different: ${places.join(" ")}`);
  for (const p of places.slice(0, -1).reverse()) { key("ArrowLeft", document.body, { altKey: true }); await until(() => where() === p && !navBusy, `back at ${p} (${where()})`); }
  assert(q("#nav-back").disabled && !q("#nav-fwd").disabled, "at the first");
  eq(treeNodes.get(st.scope).node.path, start.split(":")[0], "the hierarchy follows");
  click(q("#nav-fwd"));
  await until(() => where() === places[1] && !navBusy, "forward");
  // A new place from here: what was ahead goes.
  goToLine(1);
  assert(q("#nav-fwd").disabled, "nothing ahead");
  // Alt+arrows are not the edge search.
  const c = st.cursor;
  key("ArrowRight", document.body, { altKey: true });
  await sleep(50);
  eq(st.cursor, c, "the Cursor stays");
});

test("going back shows the place scrolled as it was left", async () => {
  await selectScope(await revealScope("tb_top.u_dut"));
  const box = q("#source");
  assert(box.scrollHeight > box.clientHeight + 20, "longer than the pane");
  box.scrollTop = 17;
  await selectScope(await revealScope("tb_top"));
  await navGo(-1);
  eq(st.source.scope_path, "tb_top.u_dut");
  eq(box.scrollTop, 17, "scrolled as before");
});
