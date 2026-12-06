// dir: golden/alias
// args: -f run.f -top tb_top -wave sim.fst
// Aliases: an FSM kept in localparams shows its state names; names set by hand, checked, saved.

async function addPath(path) {
  const id = await invoke("signal_by_path", { path });
  await addSignals([id]);
  await until(() => st.tracks.some((t) => t.row.path === path && t.track?.changes.length && !t.loading), `${path} loaded`);
  return st.tracks.findIndex((t) => t.row.path === path);
}
const texts = (ti) => st.tracks[ti].track.changes.map((c) => c.text);
const row = (path) => st.tracks.findIndex((t) => t.row.path === path);

test("an FSM in localparams shows its state names, in the waves, the value column and the source", async () => {
  await until(() => st.info && qa("#tree .node").length > 1, "loaded");
  const ti = await addPath("tb_top.u_ctrl.st");
  eq(texts(ti).slice(0, 4), ["S_IDLE", "S_WAIT", "S_SEND", "S_DONE"]);
  const wait = st.tracks[ti].track.changes.find((c) => c.text === "S_WAIT");
  await setCursor(wait.time);
  eq(st.tracks[ti].value, "S_WAIT", "value column");
  const scope = await revealScope("tb_top.u_ctrl");
  await selectScope(scope);
  await refreshAnnotations();
  await until(() => ann("st") === "S_WAIT", `source annotation (${ann("st")})`);
  const top = await addPath("tb_top.state");
  eq(texts(top).slice(0, 2), ["S_IDLE", "S_WAIT"], "through the port");
  const code = await addPath("tb_top.code");
  eq(texts(code), ["'h0", "'h3", "'h6"], "no alias: numbers");
});

test("the Alias dialog: text checked, applied; From source; Clear removes", async () => {
  const code = row("tb_top.code");
  // On the row menu.
  const nr = qa("#wave-names .row")[code];
  nr.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 50, clientY: 50 }));
  const item = qa("#ctx-menu div").find((d) => /Alias…/.test(d.textContent));
  assert(item, "Alias… in the menu");
  item.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
  await until(() => q("#alias-dialog").open, "dialog open");
  assert(/Alias of tb_top\.code/.test(q("#alias-title").textContent), q("#alias-title").textContent);
  eq(q("#alias-text").value, "");
  q("#alias-text").value = "3 THREE\n6 SIX extra";
  q("#alias-ok").click();
  await until(() => /line 2/.test(q("#alias-msg").textContent), "a mistake is told");
  assert(q("#alias-dialog").open, "and the dialog stays open");
  q("#alias-text").value = "3 THREE\n0x6 = SIX  # comment";
  q("#alias-ok").click();
  await until(() => !q("#alias-dialog").open && loaded() && texts(code).includes("SIX"), "applied");
  eq(texts(code), ["'h0", "THREE", "SIX"]);

  // From source on the FSM, after Clear.
  const ti = row("tb_top.u_ctrl.st");
  st.selectedRows = new Set([ti]);
  await aliasDialog(st.tracks[ti].row.id);
  eq(q("#alias-text").value.split("\n"), ["0 S_IDLE", "1 S_WAIT", "2 S_SEND", "3 S_DONE"]);
  q("#alias-clear").click();
  eq(q("#alias-text").value, "");
  q("#alias-ok").click();
  await until(() => !q("#alias-dialog").open && loaded() && texts(ti)[1] === "'h1", "removed: numbers");
  await aliasDialog(st.tracks[ti].row.id);
  q("#alias-source").click();
  eq(q("#alias-text").value.split("\n")[1], "1 S_WAIT", "From source brings them back");
  q("#alias-ok").click();
  await until(() => loaded() && texts(ti)[1] === "S_WAIT", "applied again");
});

test("the session keeps the aliases set by hand", async () => {
  const s = sessionState();
  eq(s.aliases["tb_top.code"], [[3, "THREE"], [6, "SIX"]]);
  eq(s.aliases["tb_top.u_ctrl.st"].length, 4);
  assert(!("tb_top.state" in s.aliases), "found in the source: not saved");
  // Restored into the running app: the hand-set alias is applied again.
  await invoke("alias_set", { signals: [st.tracks[row("tb_top.code")].row.id], names: [] });
  st.aliases.clear();
  await restoreSession({ ...s, signals: [] });
  await refetchTracks();
  await until(() => loaded() && texts(row("tb_top.code")).includes("THREE"), "restored");
});
