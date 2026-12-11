// dir: golden/basic
// args: -f run.f -top tb_top -wave sim.fst
// copy: yes
// Reload: the RTL with the waveform, what is shown kept; signal lists (rc files).

const sid = (p) => invoke("signal_by_path", { path: p });
const msgs = () => qa("#msg-list .msg .text").map((m) => m.textContent);
const file = (f) => `${st.lastReq.cwd}/${f}`;
const read = (f) => invoke("signals_read", { path: file(f) });
const write = (f, text) => invoke("signals_write", { path: file(f), text });
async function fresh(ps) {
  await until(() => st.info && qa("#tree .node").length > 2, "loaded");
  st.tracks = []; st.selectedRows.clear();
  await addSignals(await invoke("signals_by_path", { paths: ps }));
  await until(loaded, "rows read");
}
const STAGE = "tb_top.u_dut.g_stage[1].u_stage";

test("a reload with no source changed reads the waveform only", async () => {
  await fresh(["tb_top.clk"]);
  await reload("Reloaded");
  assert(/^Reloaded: waveform$/.test(q("#status-msg").textContent), q("#status-msg").textContent);
});

test("a reload with a source changed reads the RTL too; rows, groups, alias, hierarchy and source stay", async () => {
  await fresh(["tb_top.clk", "tb_top.result", `${STAGE}.dout`, "tb_top.clk"]);
  st.selectedRows = new Set([1, 2]);
  await groupTracks(selectedTracks(), "G");
  st.selectedRows = new Set([3]);
  await setAlias([await sid("tb_top.result")], [[0, "ZERO"]]);
  const id = await revealScope(STAGE);
  await selectScope(id);
  await setCursor(0);
  st.view = { t0: 10, t1: 60 };
  eq(st.source.module, "stage", "its Module shown");
  // Lines before it move everything; a signal comes in front of the others.
  const before = await read("rtl/stage.sv");
  await write("rtl/stage.sv", "// new line\n// another\n" + before.replace(");\n", ");\n  logic added;\n"));
  const bus = await read("rtl/bus_if.sv");
  await write("rtl/bus_if.sv", bus.replace("logic valid;", "logic extra;\n  logic valid;"));
  await reload("Reloaded");
  eq(q("#status-msg").textContent, "Reloaded: waveform and RTL");
  await until(loaded, "rows read");
  eq(st.tracks.map((t) => t.row.path), ["tb_top.clk", "tb_top.result", `${STAGE}.dout`, "tb_top.clk"], "the rows");
  for (const t of st.tracks) eq(t.row.id, await sid(t.row.path), `${t.row.path} has the id it has now`);
  assert(st.tracks.every((t) => t.track.changes.length), "with their changes");
  eq(st.tracks.map((t) => t.group?.name ?? ""), ["", "G", "G", ""], "the group");
  eq([...st.selectedRows], [3], "the selected row");
  eq(st.tracks[1].value, "ZERO", "the alias");
  eq([st.view.t0, st.view.t1], [10, 60], "the view");
  eq(treeNodes.get(st.scope)?.node.path, STAGE, "the Instance selected");
  eq(st.source.scope_path, STAGE, "its source");
  assert(st.source.text.startsWith("// new line"), "the new text");
  assert(st.names.has("added"), "the new signal known");
  assert(q("#stale").hidden, "not stale");
  // Sources unchanged now: the next reload is the waveform's alone.
  await reload("Reloaded");
  eq(q("#status-msg").textContent, "Reloaded: waveform");
});

test("a Filelist changed reloads the RTL; a signal gone leaves its row", async () => {
  await sleep(1100); // a later time of writing
  await write("rtl/stage.sv", (await read("rtl/stage.sv")).replace("output logic [W-1:0] dout\n", "output logic [W-1:0] dout\n"));
  const f = await read("run.f");
  await write("run.f", f + "\n// a comment\n");
  await reload("Reloaded");
  eq(q("#status-msg").textContent, "Reloaded: waveform and RTL");
  await fresh(["tb_top.clk"]);
  await addSignal(await sid(`${STAGE}.added`));
  await write("rtl/stage.sv", (await read("rtl/stage.sv")).replace("  logic added;\n", ""));
  await reload("Reloaded");
  eq(st.tracks.map((t) => t.row.path), ["tb_top.clk"], "its row goes");
  assert(msgs().some((t) => /No longer in the design.*added/.test(t)), "and is named in Messages");
});

test("a signal list saved and restored: rows, groups, duplicates; those not in the waveform are told", async () => {
  await fresh(["tb_top.clk", "tb_top.state", "tb_top.u_bus.valid", "tb_top.clk"]);
  st.selectedRows = new Set([1, 2]);
  const g = await groupTracks(selectedTracks(), "my sigs");
  g.collapsed = true;
  const text = signalsText();
  const body = text.split("\n").filter((l) => l && !l.startsWith("#"));
  eq(body, ["addSignal tb_top.clk", "addGroup -collapsed my sigs", "addSignal tb_top.state", "addSignal tb_top.u_bus.valid", "endGroup", "addSignal tb_top.clk"], "the file");
  await write("a.rc", text + "addSignal tb_top.nowhere\naddSignal tb_top.u_bus.extra\n");
  // A different file of the same design.
  await loadWave("sim.vcd");
  await fresh(["tb_top.result"]);
  await restoreSignals("a.rc");
  await until(loaded, "rows read");
  eq(st.tracks.map((t) => [t.row.path, t.group?.name ?? ""]), [["tb_top.clk", ""], ["tb_top.state", "my sigs"], ["tb_top.u_bus.valid", "my sigs"], ["tb_top.clk", ""]], "the rows");
  assert(st.tracks[1].group.collapsed, "folded");
  assert(msgs().some((t) => /2 signal\(s\) not in the waveform: tb_top\.nowhere, tb_top\.u_bus\.extra/.test(t)), "the missing ones");
  await undo();
  eq(st.tracks.map((t) => t.row.path), ["tb_top.result"], "undone");
  await write("b.rc", "addSignal tb_top.nowhere\n");
  await restoreSignals("b.rc");
  eq(st.tracks.map((t) => t.row.path), ["tb_top.result"], "none there: the rows stay");
});
