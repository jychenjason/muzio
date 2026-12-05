// dir: golden/arrays
// args: -f run.f -top tb_top -wave sim.vcd
// Array elements in a VCD, and the elements of an array too large to list.

test("an array of 1-bit elements adds a row per element, with data", async () => {
  await until(() => qa("#signals .sigrow").length, "signals");
  dblclick(byText("#signals .sigrow .nm", "flag").closest(".sigrow"));
  await until(() => st.tracks.length === 3 && idle(), "three element rows");
  eq(waveNames(), ["tb_top.flag[0]", "tb_top.flag[1]", "tb_top.flag[2]"], "rows");
  eq(waveValues(), ["0", "1", "0"], "values at 0");
  assert(!qa("#wave-names .row.nodata").length, "an element has no data");
});

test("a large array asks for elements and adds the range", async () => {
  dblclick(byText("#signals .sigrow .nm", "big").closest(".sigrow"));
  const dlg = await until(() => q("#range-dialog[open]"), "the range dialog");
  assert(/5000 elements/.test(q("#range-hint").textContent), q("#range-hint").textContent);
  q("#range-input").value = "4320:4322";
  dlg.close("ok");
  await until(() => st.tracks.length === 6 && idle(), "three more rows");
  eq(waveNames().slice(3), ["tb_top.big[4320]", "tb_top.big[4321]", "tb_top.big[4322]"], "rows");
  await setCursor(25);
  await until(() => waveValues()[4] === "7e", `big[4321] at 25 (is ${waveValues()[4]})`);
});

test("cancelling the range dialog adds nothing", async () => {
  dblclick(byText("#signals .sigrow .nm", "big").closest(".sigrow"));
  const dlg = await until(() => q("#range-dialog[open]"), "the range dialog");
  dlg.close("cancel");
  await sleep(300);
  eq(st.tracks.length, 6, "rows");
});
