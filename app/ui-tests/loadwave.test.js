// dir: golden/basic
// args: -f run.f -top tb_top
// The design opened without a Waveform File; one loaded later from the UI.

const path = (p) => invoke("signal_by_path", { path: p });
const msgTexts = () => qa("#msg-list .msg .text").map((m) => m.textContent);

test("RTL first: no waveform, rows without data, Reload off", async () => {
  await until(() => st.info && qa("#tree .node").length > 1, "loaded");
  eq(st.info.wave, null, "no Waveform File");
  assert(q("#btn-reload").disabled, "Reload wave off");
  assert(!q("#title"), "no label beside the menus");
  assert(msgTexts().some((t) => /^-f run\.f  -top tb_top  \(no waveform: File ▸ Load wave…\)  \(in \/.*golden\/basic\)$/.test(t)), `what is open, in Messages: ${msgTexts().join(" | ")}`);
  await addSignals([await path("tb_top.clk"), await path("tb_top.result")]);
  assert(st.tracks.every((t) => !t.row.bound), "rows without data");
  await setAlias([await path("tb_top.result")], [[0, "ZERO"]]);
});

test("Load wave… loads one into the open design: rows read, values, aliases kept", async () => {
  await loadWave("sim.fst");
  eq(st.info.wave, "sim.fst", "loaded");
  eq(st.info.end_time, 130, "its end time");
  assert(!q("#btn-reload").disabled, "Reload wave on");
  assert(/^-f run\.f  -top tb_top  \/.*golden\/basic\/sim\.fst  \(in /.test(msgTexts().filter((t) => t.startsWith("-f ")).at(-1)), "the Waveform File, in full, in Messages");
  await until(loaded, "rows read");
  assert(st.tracks.every((t) => t.row.bound), "the rows now have data");
  assert(st.tracks[0].track.changes.length > 5, "clk's changes");
  await setCursor(0);
  eq(st.tracks[1].value, "ZERO", "the alias set before still names result's value");
  eq(st.view.t1, 130, "the view the whole file");
  // The design was not indexed again: the tree is the same one.
  assert(qa("#tree .node").length > 1, "the hierarchy stays");
});

test("a file that is not there: an error, the waveform loaded stays; a VCD loads too", async () => {
  await loadWave("nope.fst");
  assert(/no such Waveform File/.test(q("#status-msg").textContent), q("#status-msg").textContent);
  eq(st.info.wave, "sim.fst", "still the FST");
  await loadWave("sim.vcd");
  eq(st.info.wave, "sim.vcd", "the VCD");
  await until(loaded, "rows read");
  assert(st.tracks.every((t) => t.row.bound) && st.tracks[0].track.changes.length > 5, "read from the VCD");
});

test("a refetch asked while the values of one are read is not lost", async () => {
  await until(loaded, "rows read");
  const orig = refreshValues;
  let inValues = null;
  refreshValues = async () => { inValues?.(); await sleep(150); return orig(); };
  try {
    const reached = new Promise((r) => (inValues = r));
    const first = refetchTracks();
    await reached; // the first pass reads the values now
    inValues = null;
    st.tracks[0].loading = { id: null, progress: 0 }; // as loadWave marks them
    refetchTracks();
    await first;
    await until(loaded, "the row read again", 3000);
  } finally { refreshValues = orig; }
});
