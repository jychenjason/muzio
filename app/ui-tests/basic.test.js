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
  await until(() => waveValues()[0] === "0", `rst_n value at the Cursor (is ${waveValues()[0]})`);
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
  await until(() => waveValues()[0] === "1", `rst_n after its edge (is ${waveValues()[0]})`);
  key("ArrowLeft");
  await until(() => st.cursor === 0, "back to 0");
});

test("value search finds a value of result and lands where it holds", async () => {
  await setCursor(0);
  clickWaveAt(0, 1); // selects result
  await until(() => st.selectedRows.has(1), "result selected");
  // A value result takes later: read the track and search for it.
  const ch = st.tracks[1].track.changes.filter((c) => c.time > 0 && /^'h[0-9a-f]+$/.test(c.text));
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
  const want = "'d" + parseInt(st.tracks[1].track.changes.at(-1).text.replace("'h", ""), 16);
  await until(() => idle() && waveValues()[1] === want, `decimal value ${want} (is ${waveValues()[1]})`);
  sel.value = "hex"; sel.dispatchEvent(new Event("change"));
  await until(() => idle() && /^'h[0-9a-f]+$/.test(waveValues()[1]), "hex again");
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

// ---------- settings (muzio.rc in golden/basic; removed at the end) ----------
const rc = () => window.__TAURI__.core.invoke("load_rc", { dir: st.lastReq.cwd }).then((r) => r.values);

test("the version is shown in Settings", async () => {
  const v = await window.__TAURI__.core.invoke("app_version");
  assert(/^\d+\.\d+\.\d+$/.test(v), `version ${v}`);
  click(q("#btn-settings"));
  await until(() => q("#settings-dialog[open]") && q("#about").textContent === `muzio ${v}`, "Settings with the version");
  assert(q("#rc-path").textContent.endsWith("/golden/basic/muzio.rc"), q("#rc-path").textContent);
  q("#settings-dialog").close("cancel");
});

test("Values off removes the source values and is saved", async () => {
  await until(() => qa("#source .ann").length, "values in the source");
  click(q("#opt-annotate"));
  await until(() => !qa("#source .ann").length, "no values in the source");
  await until(async () => (await rc())["source.values"] === "off", "source.values = off in muzio.rc");
  click(q("#opt-annotate"));
  await until(() => qa("#source .ann").length, "values back");
  await until(async () => (await rc())["source.values"] === "on", "source.values = on");
});

/// Drags a pane border by (dx, dy).
async function dragBorder(h, dx, dy) {
  const [x, y] = center(h);
  mouse(h, "mousedown", x, y);
  for (let i = 1; i <= 4; i++) { mouse(document, "mousemove", x + (dx * i) / 4, y + (dy * i) / 4); await sleep(10); }
  mouse(document, "mouseup", x + dx, y + dy);
  await sleep(50);
}

test("pane borders resize, stop at their limits, are saved, and reset", async () => {
  const left = q("#left"), split = q('#left > .splitter[data-var="--left-w"]');
  const w0 = left.offsetWidth;
  await dragBorder(split, 100, 0);
  await until(() => Math.abs(left.offsetWidth - (w0 + 100)) <= 1, `left width ${w0 + 100} (is ${left.offsetWidth})`);
  await until(async () => (await rc())["layout.left_width"] === String(left.offsetWidth), "layout.left_width saved");
  await dragBorder(split, -2000, 0);
  eq(left.offsetWidth, 180, "left width stops at its smallest");
  // The waveform pane: dragging its top border up makes it taller; the source keeps its smallest.
  const wave = q("#wave-pane"), wsplit = q('#wave-pane > .splitter');
  const h0 = wave.offsetHeight;
  await dragBorder(wsplit, 0, -60);
  await until(() => Math.abs(wave.offsetHeight - (h0 + 60)) <= 1, `wave height ${h0 + 60} (is ${wave.offsetHeight})`);
  await dragBorder(wsplit, 0, -3000);
  assert(q("#source-pane").offsetHeight >= 139, `source height ${q("#source-pane").offsetHeight}`);
  // The waveform's name column.
  const names = q("#wave-head-names"), n0 = names.offsetWidth;
  await dragBorder(q('#wave-head-names .splitter'), -1000, 0);
  eq(names.offsetWidth, 100, "names column stops at its smallest");
  assert(q("#wave-names").offsetWidth === 100, "rows follow the header");
  // Double-click resets one; Reset pane sizes resets all and clears muzio.rc's layout keys.
  mouse(split, "dblclick", ...center(split));
  await until(() => left.offsetWidth === w0, `left width back to ${w0}`);
  click(q("#btn-settings"));
  await until(() => q("#settings-dialog[open]"), "Settings");
  click(q("#layout-reset"));
  q("#settings-dialog").close("cancel");
  await until(() => names.offsetWidth === n0 && wave.offsetHeight === h0, "all sizes back");
  await until(async () => !Object.keys(await rc()).some((k) => k.startsWith("layout.")), "no layout keys left");
});

test("the trace panel's border resizes it, leaving the source its smallest", async () => {
  click(byText("#signals .sigrow .nm", "result").closest(".sigrow"));
  key("d");
  const panel = await until(() => !q("#trace-panel").hidden && q("#trace-panel"), "the trace panel");
  const h0 = panel.offsetHeight;
  await dragBorder(q("#trace-panel > .splitter"), 0, -50);
  await until(() => Math.abs(panel.offsetHeight - (h0 + 50)) <= 1, `trace height ${h0 + 50} (is ${panel.offsetHeight})`);
  await dragBorder(q("#trace-panel > .splitter"), 0, -3000);
  assert(q("#source-pane").clientHeight - panel.offsetHeight >= 99, `source left ${q("#source-pane").clientHeight - panel.offsetHeight}`);
  mouse(q("#trace-panel > .splitter"), "dblclick", ...center(q("#trace-panel > .splitter")));
  click(q("#trace-close"));
});

test("pane fonts are set in Settings, saved, and read back", async () => {
  click(q("#btn-settings"));
  await until(() => q("#settings-dialog[open]"), "Settings");
  await until(() => qa("#font-list option").length, "installed fonts listed");
  const row = (p) => q(`#font-table tr[data-font="${p}"]`);
  row("source").querySelector(".ff").value = "DejaVu Sans Mono";
  row("source").querySelector(".fs").value = "16";
  row("hierarchy").querySelector(".fs").value = "15";
  q("#settings-dialog").close("ok");
  await until(() => getComputedStyle(q("#source")).fontSize === "16px", "source at 16px");
  assert(/DejaVu Sans Mono/.test(getComputedStyle(q("#source")).fontFamily), getComputedStyle(q("#source")).fontFamily);
  eq(getComputedStyle(q("#tree")).fontSize, "15px", "hierarchy size");
  eq(getComputedStyle(q("#signals")).fontSize, "13px", "signals keep the default");
  const v = await until(async () => { const r = await rc(); return r["font.source"] && r; }, "fonts saved");
  eq([v["font.source"], v["font.source.size"], v["font.hierarchy.size"], v["font.signals"]], ["DejaVu Sans Mono", "16", "15", undefined], "muzio.rc");
  // A muzio.rc written by hand is read when the directory is opened.
  await window.__TAURI__.core.invoke("save_rc", { dir: st.lastReq.cwd, values: { "font.signals.size": "18", "layout.left_width": "400", "source.values": "off" } });
  await loadSettings(st.lastReq.cwd);
  eq(getComputedStyle(q("#signals")).fontSize, "18px", "signals size read back");
  eq(q("#left").offsetWidth, 400, "left width read back");
  await until(() => !qa("#source .ann").length && !q("#opt-annotate").checked, "values off read back");
});

test("the Signals pane lists the kinds asked for, filters names, and saves the kinds", async () => {
  const node = qa("#tree .node").find((e) => e.textContent.includes("u_dut"));
  click(node);
  const names = () => qa("#signals .sigrow .nm").map((e) => e.textContent).sort().join(" ");
  await until(() => names() === "N chain clk last_pkt result rst_n state", `u_dut's 7 signals (is ${names()})`);
  eq(q("#sig-kinds").textContent, "All ▾", "button");
  const menu = q("#sig-kinds-menu"), box = (k) => q(`input[data-kind="${k}"]`, menu);
  const toggle = (k) => { box(k).checked = !box(k).checked; box(k).dispatchEvent(new Event("change", { bubbles: true })); };
  click(q("#sig-kinds"));
  await until(() => !menu.hidden, "the kinds menu");
  // One kind at a time: All off, then each on and off again.
  toggle("all");
  await until(() => names() === "" && q("#sig-kinds").textContent === "None ▾", "none listed");
  for (const [k, want] of [["input", "clk rst_n"], ["output", "result state"], ["inout", ""], ["internal", "chain last_pkt"], ["parameter", "N"]]) {
    toggle(k);
    await until(() => names() === want, `${k}: ${want} (is ${names()})`);
    toggle(k);
  }
  click(q('button[data-preset="input,output,inout"]', menu));
  await until(() => names() === "clk result rst_n state" && q("#sig-kinds").textContent === "Ports ▾", "Ports");
  eq(q("#signals-count").textContent, "4/7", "count");
  await until(async () => (await rc())["signals.show"] === "input,output,inout", "signals.show saved");
  // Read back from muzio.rc, as on opening the directory.
  await loadSettings(st.lastReq.cwd);
  await until(() => names() === "clk result rst_n state", "Ports read back");
  click(document.body); // closes the menu
  await until(() => menu.hidden, "menu closed");
  // The name filter, with the kinds.
  const f = q("#sig-filter");
  const type = (v) => { f.value = v; f.dispatchEvent(new Event("input")); };
  type("r*");
  await until(() => names() === "result rst_n", `r* (is ${names()})`);
  type("st");
  await until(() => names() === "rst_n state", "st anywhere");
  click(q("#sig-kinds"));
  toggle("all");
  type("*pkt");
  await until(() => names() === "last_pkt" && q("#signals-count").textContent === "1/7", "*pkt among all");
  key("Escape", f);
  await until(() => names().split(" ").length === 7 && f.value === "", "Escape clears the filter");
  await until(async () => (await rc())["signals.show"] === "all", "signals.show = all");
  click(document.body);
});

test("dragging over the waves zooms to that span; the Cursor stays", async () => {
  await until(() => st.tracks.length && idle(), "rows");
  click(q("#zoom-fit"));
  await setCursor(5);
  const c = q("#wave-canvas"), y = c.getBoundingClientRect().top + ROW_H / 2;
  const [x0, x1] = [waveX(20), waveX(60)];
  mouse(c, "mousedown", x0, y);
  for (let i = 1; i <= 5; i++) { mouse(document, "mousemove", x0 + ((x1 - x0) * i) / 5, y); await sleep(10); }
  assert(!q("#zoom-band").hidden && /–/.test(q("#zoom-band").textContent), "the span is shown while dragging");
  mouse(document, "mouseup", x1, y);
  const px = 130 / c.clientWidth; // one pixel, in time, at the fit view
  await until(() => Math.abs(st.view.t0 - 20) <= 2 * px && Math.abs(st.view.t1 - 60) <= 2 * px, `view 20–60 (is ${st.view.t0}–${st.view.t1})`);
  assert(q("#zoom-band").hidden, "band gone");
  await until(() => st.cursor === 5, `cursor still 5 (is ${st.cursor})`);
  // A small wobble is still a click.
  mouse(c, "mousedown", waveX(40), y); mouse(document, "mousemove", waveX(40) + 2, y); mouse(document, "mouseup", waveX(40) + 2, y);
  await until(() => Math.abs(st.cursor - 40) <= 1, "a click, not a zoom");
  click(q("#zoom-fit"));
});

test("Snap to changes puts the Cursor on the clicked signal's nearest change", async () => {
  await until(() => idle(), "rows loaded");
  const ti = st.tracks.findIndex((t) => t.row.path === "tb_top.result");
  const ch = st.tracks[ti].track.changes.map((c) => c.time).filter((t) => t > 0);
  assert(ch.length >= 3, "result changes");
  const [a, b] = [ch[1], ch[2]];
  const near = a + Math.floor((b - a) / 4); // nearer to a than to b
  clickWaveAt(near, ti); // Snap off: where clicked
  await until(() => Math.abs(st.cursor - near) <= 1, `cursor at ${near} (is ${st.cursor})`);
  click(q("#opt-snap"));
  await until(async () => (await rc())["wave.snap"] === "on", "wave.snap = on");
  clickWaveAt(near, ti);
  await until(() => st.cursor === a, `snapped to ${a} (is ${st.cursor})`);
  clickWaveAt(b - 1, ti);
  await until(() => st.cursor === b, `snapped to ${b} (is ${st.cursor})`);
  click(q("#opt-snap"));
  clickWaveAt(near, ti);
  await until(() => Math.abs(st.cursor - near) <= 1, "Snap off again");
});

test("a narrow left column keeps its panes inside it, clear of the source", async () => {
  click(qa("#tree .node").find((e) => e.textContent.includes("u_dut")));
  await until(() => qa("#signals .sigrow").length > 0, "signals");
  // Also with the kinds button at its longest.
  const kindsOf = [SIG_KINDS, ["input", "output", "internal"], ["input", "output", "inout", "internal"]];
  for (const [w, kinds] of [260, LAYOUT["--left-w"].min].flatMap((w) => kindsOf.map((k) => [w, k]))) {
    setKinds(kinds);
    applySize("--left-w", w);
    await sleep(50);
    const L = q("#left").getBoundingClientRect();
    eq(Math.round(q("#source-pane").getBoundingClientRect().left), Math.round(L.right), `source starts where the left column ends (${w})`);
    for (const el of [...q("#left").children, q("#sig-kinds"), q("#sig-filter")]) {
      if (el.classList.contains("splitter")) continue;
      const r = el.getBoundingClientRect();
      assert(r.right <= L.right + 0.5, `${el.id || el.className} ends at ${r.right}, past the left column's ${L.right} (width ${w}, ${q("#sig-kinds").textContent})`);
    }
  }
  setKinds(["input", "output", "inout", "internal"]);
  eq(q("#sig-kinds").textContent, "All − param ▾", "the four kinds but parameters");
  setKinds(["input", "internal"]);
  eq(q("#sig-kinds").textContent, "in, int ▾", "two kinds");
  setKinds(SIG_KINDS);
  // The border's handle is still there on both sides of the border.
  const L = q("#left").getBoundingClientRect(), y = L.top + 100;
  for (const dx of [-2, 2]) {
    const el = document.elementFromPoint(L.right + dx, y);
    assert(el?.classList.contains("splitter"), `handle at ${dx} px from the border (is ${el?.tagName}#${el?.id}.${el?.className})`);
  }
  resetSize("--left-w");
});

test("cleanup: settings back to defaults, muzio.rc removed", async () => {
  const keys = Object.keys(await rc());
  await window.__TAURI__.core.invoke("save_rc", { dir: st.lastReq.cwd, values: Object.fromEntries(keys.map((k) => [k, null])) });
  await loadSettings(st.lastReq.cwd);
  eq(Object.keys(await rc()).length, 0, "muzio.rc keys");
  assert(q("#opt-annotate").checked, "values on");
});

test("values read as Verilog numbers in each radix; the value search takes them with or without the base", async () => {
  await addSignals([await invoke("signal_by_path", { path: "tb_top.result" })]);
  await until(loaded, "rows read");
  const sel = q("#radix");
  const ri = st.tracks.findLastIndex((t) => t.row.path === "tb_top.result");
  const clk = st.tracks.findIndex((t) => t.row.path === "tb_top.clk");
  const last = () => st.tracks[ri].track.changes.at(-1);
  const n = () => parseInt(last().text.replace(/^'h/, ""), 16);
  await until(() => idle() && /^'h[1-9a-f][0-9a-f]*$/.test(last().text), `hex without leading zeros (is ${last().text})`);
  const v = n();
  for (const [r, want] of [["dec", `'d${v}`], ["bin", `'b${v.toString(2).padStart(8, "0")}`], ["signed", `'sd${v}`], ["hex", `'h${v.toString(16)}`]]) {
    sel.value = r; sel.dispatchEvent(new Event("change"));
    await until(() => idle() && last().text === want, `${r}: ${want} (is ${last().text})`);
  }
  if (clk >= 0) eq(st.tracks[clk].track.changes.at(-1).text.length, 1, "a 1-bit value: its bit alone");
  // Searching for 8'h.. lands on the change that shows it.
  st.selectedRows = new Set([ri]); selectSignal(st.tracks[ri].row.id, "wave", false);
  await setCursor(0);
  const input = q("#value-search");
  input.value = `8'h${v.toString(16).padStart(2, "0")}`;
  key("Enter", input);
  await until(() => st.cursor === last().time, `found with 8'h (cursor ${st.cursor}, want ${last().time})`);
});
