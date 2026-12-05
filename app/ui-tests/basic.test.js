// dir: golden/basic
// args: -f run.f -top tb_top -wave sim.fst
// The main paths of the UI on golden/basic: hierarchy, source values, adding signals, the
// Cursor, edge and value search, radix, tracing, and both directions of drag and drop.

test("hierarchy shows the Tops and the package", async () => {
  await until(() => st.info, "the design to open");
  const names = await until(() => { const n = qa("#tree .node .nm, #tree .node").map((e) => e.textContent); return n.length >= 4 && n; }, "tree nodes");
  for (const n of ["tb_top", "u_bus", "u_dut", "tb_pkg"]) assert(names.some((x) => x.includes(n)), `${n} not in the hierarchy: ${names}`);
});

test("the Signals list shows tb_top's signals", async () => {
  const sigs = await until(() => { const s = qa("#signals .sigrow .nm").map((e) => e.textContent); return s.length && s; }, "signals");
  for (const n of ["clk", "rst_n", "result", "state"]) assert(sigs.includes(n), `${n} missing: ${sigs}`);
  assert(!qa("#signals .sigrow.unbound").some((e) => ["clk", "rst_n", "result"].includes(q(".nm", e).textContent)), "bound signals shown as Unbound");
});

test("source shows values at the Cursor", async () => {
  await until(() => qa("#source .ann").length, "annotations");
  eq(ann("rst_n"), "0", "rst_n at 0");
  eq(ann("state"), "IDLE", "state at 0 (enum name)");
});

test("double-click in the Signals list adds a row with data", async () => {
  dblclick(byText("#signals .sigrow .nm", "rst_n").closest(".sigrow"));
  dblclick(byText("#signals .sigrow .nm", "result").closest(".sigrow"));
  await until(() => st.tracks.length === 2 && idle(), "two rows to load");
  eq(waveNames(), ["tb_top.rst_n", "tb_top.result"], "rows");
  eq(waveValues()[0], "0", "rst_n value at the Cursor");
});

test("clicking the waveform moves the Cursor; values and source follow", async () => {
  clickWaveAt(50, 0);
  await until(() => Math.abs(st.cursor - 50) <= 1 && waveValues()[0] === "1", "cursor at 50 with rst_n 1");
  await until(() => ann("rst_n") === "1", "source value of rst_n at 50");
  assert(q("#cursor-info").textContent.startsWith("Cursor 5"), `cursor info: ${q("#cursor-info").textContent}`);
});

test("next and previous edge of rst_n", async () => {
  clickWaveAt(1, 0); // selects the rst_n row
  await until(() => st.cursor <= 2 && waveValues()[0] === "0", "cursor near 0");
  key("ArrowRight");
  await until(() => st.cursor === 12, "rst_n rising at 12 (cursor " + st.cursor + ")");
  eq(waveValues()[0], "1", "rst_n after its edge");
  key("ArrowLeft");
  await until(() => st.cursor === 0, "back to 0");
});

test("value search finds a value of result and lands where it holds", async () => {
  await setCursor(0);
  clickWaveAt(0, 1); // selects result
  await until(() => st.selectedRows.has(1), "result selected");
  // A value result takes later: read the track and search for it.
  const ch = st.tracks[1].track.changes.filter((c) => c.time > 0 && /^[0-9a-f]+$/.test(c.text));
  assert(ch.length >= 2, "result never changes");
  const want = ch[ch.length - 1];
  const input = q("#value-search");
  input.value = want.text;
  key("Enter", input);
  await until(() => st.cursor === want.time, `cursor at ${want.time} (is ${st.cursor})`);
  await until(() => waveValues()[1] === want.text, "value column");
  key("Enter", Object.assign(input, { value: "zzz_never" }));
  await until(() => /not found/.test(q("#status-msg").textContent), "not-found message");
  eq(st.cursor, want.time, "cursor stays after a failed search");
});

test("radix change reformats values", async () => {
  const sel = q("#radix");
  sel.value = "dec"; sel.dispatchEvent(new Event("change"));
  const want = String(parseInt(st.tracks[1].track.changes.at(-1).text, 16));
  await until(() => idle() && waveValues()[1] === want, `decimal value ${want} (is ${waveValues()[1]})`);
  sel.value = "hex"; sel.dispatchEvent(new Event("change"));
  await until(() => idle() && /^[0-9a-f]+$/.test(waveValues()[1]), "hex again");
});

test("Trace Driver lists the drivers of result", async () => {
  click(byText("#signals .sigrow .nm", "result").closest(".sigrow"));
  await until(() => st.selected != null, "selection");
  key("d");
  await until(() => !q("#trace-panel").hidden && qa("#trace-list .hit").length, "trace hits");
  assert(/Drivers of tb_top\.result/.test(q("#trace-title").textContent), q("#trace-title").textContent);
  assert(qa("#trace-list .hit").some((h) => /dut\.sv|stage\.sv/.test(h.textContent)), "no driver in the dut");
  click(q("#trace-close"));
});

test("dragging an Instance onto the waveform adds its signals", async () => {
  const before = st.tracks.length;
  const node = qa("#tree .node").find((e) => e.textContent.includes("u_dut"));
  await dragTo(node, q("#wave-pane"));
  await until(() => st.tracks.length > before && idle(), "u_dut signals to load");
  assert(waveNames().some((n) => n.startsWith("tb_top.u_dut.")), `rows: ${waveNames()}`);
});

test("dragging a row onto the source jumps to its declaration", async () => {
  const row = qa("#wave-names .row").find((e) => e.textContent.trim().startsWith("tb_top.u_dut."));
  const path = row.textContent.trim();
  await dragTo(row, q("#source"));
  await until(() => st.source && /dut\.sv$/.test(st.source.file) && q("#source .ln.hl"), "dut source with a line marked");
  eq(q("#signals-scope").textContent, "tb_top.u_dut", "Signals list scope");
  assert(path.length > 0, "row path");
});

test("Delete removes the selected rows", async () => {
  const n = st.tracks.length;
  clickWaveAt(st.view.t0 + 1, 0);
  await until(() => st.selectedRows.size === 1, "a row selected");
  key("Delete");
  await until(() => st.tracks.length === n - 1, "one row fewer");
  assert(!waveNames().includes("tb_top.rst_n"), "rst_n still there");
});

test("the Open dialog starts from the open design and offers the Filelist's Tops", async () => {
  click(q("#btn-open"));
  const f = await until(() => q("#open-dialog[open] form"), "the Open dialog");
  eq([f.filelist.value, f.top.value, f.wave.value], ["run.f", "tb_top", "sim.fst"], "fields");
  assert(f.cwd.value.endsWith("/golden/basic"), `cwd: ${f.cwd.value}`);
  const opts = await until(() => { const o = qa("#top-candidates option"); return o.length && o; }, "Top choices");
  eq(opts.filter((o) => o.textContent === "likely Top").map((o) => o.value), ["tb_top"], "likely Tops");
  for (const m of ["dut", "stage"]) assert(opts.some((o) => o.value === m), `${m} not offered`);
  eq(qa("#open-dialog [data-pick]").length, 3, "Browse buttons");
  q("#open-dialog").close("cancel");
});
