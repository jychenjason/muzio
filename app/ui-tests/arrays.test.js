// dir: golden/arrays
// args: -f run.f -top tb_top -wave sim.vcd
// Array elements in a VCD, and the elements of an array too large to list.

test("an array of 1-bit elements adds a row, open to one per element, with data", async () => {
  await until(() => qa("#signals .sigrow").length, "signals");
  dblclick(byText("#signals .sigrow .nm", "flag").closest(".sigrow"));
  // The rows are drawn after their values are read: wait for them on screen.
  await until(() => qa("#wave-names .row").length === 4 && idle(), "the array and three elements");
  eq(waveNames(), ["tb_top.flag", "tb_top.flag[0]", "tb_top.flag[1]", "tb_top.flag[2]"], "rows");
  // The value column is read after the tracks: wait for it.
  await until(() => waveValues().join() === ",0,1,0", `values at 0 (are ${JSON.stringify(waveValues())})`);
  assert(!qa("#wave-names .row.nodata").length, "an element has no data");
});

test("a large array asks for elements and adds the range", async () => {
  dblclick(byText("#signals .sigrow .nm", "big").closest(".sigrow"));
  const dlg = await until(() => q("#range-dialog[open]"), "the range dialog");
  assert(/5000 elements/.test(q("#range-hint").textContent), q("#range-hint").textContent);
  q("#range-input").value = "4320:4322";
  dlg.close("ok");
  await until(() => st.tracks.length === 4 && idle(), "three more rows");
  eq(waveNames().slice(4), ["tb_top.big[4320]", "tb_top.big[4321]", "tb_top.big[4322]"], "rows");
  await setCursor(25);
  await until(() => waveValues()[5] === "'h7e", `big[4321] at 25 (is ${waveValues()[5]})`);
});

test("cancelling the range dialog adds nothing", async () => {
  dblclick(byText("#signals .sigrow .nm", "big").closest(".sigrow"));
  const dlg = await until(() => q("#range-dialog[open]"), "the range dialog");
  dlg.close("cancel");
  await sleep(300);
  eq(st.tracks.length, 4, "rows");
});

test("a thousand rows: only those in view are made, and scrolling brings the others", async () => {
  dblclick(byText("#signals .sigrow .nm", "big").closest(".sigrow"));
  const dlg = await until(() => q("#range-dialog[open]"), "the range dialog");
  q("#range-input").value = "0:999";
  dlg.close("ok");
  await until(() => st.tracks.length === 1004 && idle(), "a thousand more rows", 30000);
  // Adding ends with a last render and its status: a row element held across it would be gone.
  await until(() => /Added 1000 signals/.test(q("#status-msg").textContent), `added (${q("#status-msg").textContent})`, 30000);
  const made = qa("#wave-names .row").length;
  assert(made < 200, `${made} row elements for ${st.tracks.length} rows`);
  eq(qa("#wave-values .row").length, made, "as many values");
  const body = q("#wave-body");
  eq(q("#wave-names").offsetHeight, visibleRows().length * 22, "the column is as tall as all rows");
  body.scrollTop = body.scrollHeight;
  body.dispatchEvent(new Event("scroll"));
  const last = await until(() => qa("#wave-names .row").find((e) => rowText(e) === "tb_top.big[999]"), "the last row made");
  await sleep(50);
  assert(last.isConnected, "the row element is still the one shown");
  const r = last.getBoundingClientRect(), b = body.getBoundingClientRect();
  assert(r.top >= b.top && r.bottom <= b.bottom + 1, `the last row in view (${r.top}..${r.bottom} in ${b.top}..${b.bottom})`);
  // Its value sits beside it, and its menu is its own.
  const v = qa("#wave-values .row").find((e) => e.style.top === last.style.top);
  assert(v, "its value at the same height");
  last.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.left + 5, clientY: r.top + 5 }));
  const item = qa("#ctx-menu div").find((d) => /^Copy name/.test(d.textContent));
  item.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
  await until(() => /tb_top\.big\[999\]/.test(q("#status-msg").textContent), `copied its name (${q("#status-msg").textContent})`);
  body.scrollTop = 0;
  body.dispatchEvent(new Event("scroll"));
  await until(() => qa("#wave-names .row")[0]?.textContent.trim() === "▾tb_top.flag[0:2]", "back at the top");
});
