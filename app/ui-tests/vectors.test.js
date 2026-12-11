// dir: golden/vectors
// args: -f run.f -top tb_top -wave sim.vcd
// Ranges after the waveform's names; a double-click opens a vector or array by one dimension; names at the right.

const rowEl = (i) => q(`#wave-names .row[data-i="${i}"]`);
const texts = () => qa("#wave-names .row .nm").map((e) => e.textContent.replace("tb_top.", ""));
async function fresh(...names) {
  await until(() => st.info && qa("#tree .node").length, "loaded");
  st.tracks = []; st.selectedRows.clear();
  await addSignals(await invoke("signals_by_path", { paths: names.map((n) => `tb_top.${n}`) }));
  await until(loaded, "rows read");
}
const shows = (want, what) => until(() => texts().join(" ") === want, `${what} (${texts().join(" ")})`, 4000);
const values = (want, what) => until(() => waveValues().join(" ") === want, `${what} (${waveValues().join(" ")})`, 4000);

test("ranges as declared, with parameters, macros and typedefs evaluated", async () => {
  await fresh("bit1", "par", "mac", "td", "state", "up", "two", "n");
  eq(texts(), ["bit1", "par[7:0]", "mac[11:0]", "td[7:0]", "state[1:0]", "up[0:3]", "two[1:0][3:0]", "n[31:0]"], "names");
});

test("a double-click opens a vector into its bits, from 0 up, and closes it", async () => {
  await fresh("par", "bit1");
  await setCursor(0);
  dblclick(rowEl(0));
  await shows("par[7:0] par[0] par[1] par[2] par[3] par[4] par[5] par[6] par[7] bit1", "the bits under it");
  await values("'h5 1 0 1 0 0 0 0 0 0", "their values");
  await setCursor(15);
  await values("'h4 0 0 1 0 0 0 0 0 1", "values at 15");
  eq(visibleRows()[1].changes.map((c) => c.time + c.bits), ["01", "100"], "bit 0's own changes");
  eq(visibleRows()[3].changes.map((c) => c.time + c.bits), ["01"], "bit 2 does not change");
  eq(st.tracks.length, 2, "still one row of the signal");
  dblclick(rowEl(0));
  await shows("par[7:0] bit1", "closed");
  // The bits hidden with the hierarchy too, and opened by the arrow.
  click(q("#opt-wave-path"));
  click(q(".twist", rowEl(0)));
  await until(() => texts()[1] === "par[0]", "opened by its arrow");
  assert(!rowEl(1).textContent.includes("tb_top"), "without the path");
  click(q("#opt-wave-path"));
  await invoke("save_rc", { dir: st.lastReq.cwd, values: { "wave.hierarchy": null } });
});

test("a range numbered from the left, and two packed dimensions opened one at a time", async () => {
  await fresh("up");
  await setCursor(0);
  dblclick(rowEl(0));
  await shows("up[0:3] up[0] up[1] up[2] up[3]", "up's bits");
  await values("'h8 1 0 0 0", "bit 0 is the leftmost");
  await fresh("two");
  dblclick(rowEl(0));
  await shows("two[1:0][3:0] two[0][3:0] two[1][3:0]", "the first dimension");
  await values("'ha3 'h3 'ha", "its elements' values");
  dblclick(rowEl(2));
  await shows("two[1:0][3:0] two[0][3:0] two[1][3:0] two[1][0] two[1][1] two[1][2] two[1][3]", "then the second");
  await values("'ha3 'h3 'ha 0 1 0 1", "bits of two[1]");
});

test("an unpacked array is one row, open when added; its elements open in turn", async () => {
  await fresh("mem");
  await setCursor(25);
  await shows("mem[0:1][7:0] mem[0][7:0] mem[1][7:0]", "its elements");
  await values(" 'h11 'h23", "their values");
  dblclick(rowEl(1));
  await until(() => texts()[2] === "mem[0][0]" && visibleRows().length === 11, "an element's bits");
  dblclick(rowEl(0));
  await shows("mem[0:1][7:0]", "closed");
});

test("a double-click on a single bit goes to its declaration; open rows are kept in a signal list and re-read", async () => {
  await fresh("bit1", "two");
  dblclick(rowEl(0));
  await until(() => hlLineNo() === 9, "bit1's declaration");
  dblclick(rowEl(1));
  await until(() => visibleRows().length === 4, "two open");
  st.radix = "bin"; await refetchTracks();
  await until(() => waveValues()[3] === "'b1111" || waveValues()[3] === "'b1010", `in binary (${waveValues()})`);
  st.radix = "hex"; await refetchTracks();
  await reload("again");
  await until(() => idle() && visibleRows().length === 4 && visibleRows()[3].changes.length === 2, "still open after a reload, with data");
});

test("names end at the right of their column; a long one shows its end", async () => {
  await fresh("bit1", "par");
  const right = (i) => Math.round(rowEl(i).getBoundingClientRect().right - q(".nm", rowEl(i)).getBoundingClientRect().right);
  eq([right(0), right(1)], [8, 8], "right edges");
  const left = q("#wave-names .twist").getBoundingClientRect().left - q("#wave-names").getBoundingClientRect().left;
  assert(left < 10, `the arrow stays at the left (${left})`);
  applySize("--names-w", 100);
  q("#wave-names").style.fontSize = "24px";
  renderWaveRows();
  const bar = q("#names-scroll");
  assert(!bar.hidden, "a scroll bar");
  eq(right(1), 8, "the end in view");
  bar.scrollLeft = 0;
  bar.dispatchEvent(new Event("scroll"));
  await until(() => q(".nm", rowEl(1)).getBoundingClientRect().left >= rowEl(1).getBoundingClientRect().left, `its start scrolled to (name ${q(".nm", rowEl(1)).getBoundingClientRect().left}, back ${namesBack}, bar ${bar.scrollLeft} of ${bar.scrollWidth}-${bar.clientWidth}, row ${rowEl(1).getBoundingClientRect().left}, css ${getComputedStyle(q(".nm", rowEl(1))).marginRight})`, 3000);
  q("#wave-names").style.fontSize = "";
  resetSize("--names-w");
});
