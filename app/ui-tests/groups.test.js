// dir: golden/basic
// args: -f run.f -top tb_top -wave sim.fst
// Groups of waveform rows, and moving rows by dragging them within the names column.

const paths = () => st.tracks.map((t) => t.row.path.replace("tb_top.", ""));
/// The names column as shown: "[name]" for a group's header, "  x" for a row in a group.
const shown = () => visibleRows().map((r) => (r.head ? `[${r.head.name}]` : (r.t.group ? "  " : "") + r.name.replace("tb_top.", "")));
const rowEl = (i) => q(`#wave-names .row[data-i="${i}"]`);
async function addPaths(ps) {
  const ids = [];
  for (const path of ps) ids.push(await invoke("signal_by_path", { path: `tb_top.${path}` }));
  await addSignals(ids);
  await until(loaded, "rows read");
}
async function fresh(ps) {
  await until(() => st.info && qa("#tree .node").length > 2, "loaded");
  st.tracks = []; st.selectedRows.clear();
  await addPaths(ps);
}
function selectRows(...idx) { st.selectedRows = new Set(idx); renderWaveRows(); }
/// Names the group in the name dialog.
async function answerName(name) {
  await until(() => q("#name-dialog").open, `the name dialog (rows ${shown().join(",")}; selected ${[...st.selectedRows]})`, 3000);
  q("#name-input").value = name;
  q("#name-ok").click();
  await until(() => !q("#name-dialog").open, "the dialog to close");
  await sleep(0);
}
/// Drags names row `i` to `frac` rows down from the top of the names column (2.5: the middle of
/// row 2; 2: the line between rows 1 and 2).
async function dragRow(i, frac) {
  const el = rowEl(i), [x0, y0] = center(el);
  const top = q("#wave-names").getBoundingClientRect().top, y1 = top + frac * ROW_H;
  mouse(el, "mousedown", x0, y0);
  for (let k = 1; k <= 5; k++) { mouse(document, "mousemove", x0, y0 + ((y1 - y0) * k) / 5); await sleep(10); }
  mouse(document.elementFromPoint(x0, y1) || document, "mouseup", x0, y1);
  await until(() => !suppressClick, "the drag to finish");
}

test("G groups the selected rows under a header; the arrow folds the group; Undo ungroups", async () => {
  await fresh(["clk", "rst_n", "state", "u_bus.valid", "result"]);
  selectRows(1, 3);
  key("g");
  await answerName("ctl");
  eq(shown(), ["clk", "[ctl]", "  rst_n", "  u_bus.valid", "state", "result"], "the group where its first row was");
  assert(rowEl(1).classList.contains("group") && /ctl \(2\)/.test(rowEl(1).textContent), rowEl(1).textContent);
  assert(rowEl(2).classList.contains("ingroup"), "its rows indented");
  click(rowEl(1).querySelector(".twist"));
  eq(shown(), ["clk", "[ctl]", "state", "result"], "collapsed");
  click(rowEl(1).querySelector(".twist"));
  eq(shown().length, 6, "expanded");
  // A click on the header selects the group's rows (so Delete or a drag takes them all).
  click(rowEl(1));
  eq(selectedTracks().map((t) => t.row.path), ["tb_top.rst_n", "tb_top.u_bus.valid"], "the header selects its rows");
  key("z", document.body, { ctrlKey: true });
  await until(() => !groupsOf().length, "undone");
  eq(shown(), ["clk", "rst_n", "state", "u_bus.valid", "result"], "back as before");
  key("y", document.body, { ctrlKey: true });
  await until(() => groupsOf().length, "redone");
  eq(shown(), ["clk", "[ctl]", "  rst_n", "  u_bus.valid", "state", "result"], "grouped again");
});

test("the row menu groups and ungroups; the header menu renames, ungroups and removes", async () => {
  await fresh(["clk", "rst_n", "state", "u_bus.valid"]);
  selectRows(2, 3);
  const menu = (i) => { const [x, y] = center(rowEl(i)); mouse(rowEl(i), "contextmenu", x, y); return qa("#ctx-menu div").map((d) => d.firstChild.textContent); };
  const pick = (re) => qa("#ctx-menu div").find((d) => re.test(d.textContent)).dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
  assert(menu(2).includes("Group rows…"), "Group rows… on a row");
  pick(/^Group rows/);
  await answerName("data");
  eq(shown(), ["clk", "rst_n", "[data]", "  state", "  u_bus.valid"], "grouped from the menu");
  eq(menu(2), ["Rename group…", "Collapse", "Ungroup", "Remove group and its rows"], "the header's menu");
  pick(/^Rename/);
  await answerName("bus");
  eq(shown()[2], "[bus]", "renamed");
  selectRows();
  assert(menu(3).includes("Remove from group"), "Remove from group on a row in one");
  pick(/^Remove from group/);
  eq(shown(), ["clk", "rst_n", "[bus]", "  u_bus.valid", "state"], "out of the group, below it");
  menu(2); pick(/^Ungroup/);
  eq(shown(), ["clk", "rst_n", "u_bus.valid", "state"], "ungrouped, the rows stay");
  selectRows(0, 1);
  key("g");
  await answerName("G1");
  menu(0); pick(/^Remove group/);
  eq(shown(), ["u_bus.valid", "state"], "the group's rows removed");
  key("z", document.body, { ctrlKey: true });
  await until(() => st.tracks.length === 4, "undone");
  eq(shown(), ["[G1]", "  clk", "  rst_n", "u_bus.valid", "state"], "back, still grouped");
});

test("dragging rows within the names column moves them: between rows, into a group, out of it", async () => {
  await fresh(["clk", "rst_n", "state", "u_bus.valid", "result"]);
  await dragRow(0, 3);
  eq(shown(), ["rst_n", "state", "clk", "u_bus.valid", "result"], "clk dropped on the line above row 3");
  eq(selectedTracks().map((t) => t.row.path), ["tb_top.clk"], "the moved row is selected");
  await dragRow(4, 0.1);
  eq(shown(), ["result", "rst_n", "state", "clk", "u_bus.valid"], "to the top");
  selectRows(1, 2);
  key("g");
  await answerName("A");
  eq(shown(), ["result", "[A]", "  rst_n", "  state", "clk", "u_bus.valid"], "a group");
  // Onto the middle of the header: into the group, at its end.
  await dragRow(5, 1.5);
  eq(shown(), ["result", "[A]", "  rst_n", "  state", "  u_bus.valid", "clk"], "into A at its end");
  // Between two of its rows: into the group there.
  await dragRow(0, 4);
  eq(shown(), ["[A]", "  rst_n", "  state", "  result", "  u_bus.valid", "clk"], "result into A between state and u_bus.valid");
  // Below all rows: out of the group, at the end.
  await dragRow(2, 9);
  eq(shown(), ["[A]", "  rst_n", "  result", "  u_bus.valid", "clk", "state"], "state out, at the end");
  // Selected rows go together.
  selectRows(4, 3);
  const before = st.selected;
  await dragRow(5, 1);
  eq(shown(), ["[A]", "  clk", "  state", "  rst_n", "  result", "  u_bus.valid"], "clk and state together, in list order, at A's top");
  eq(st.selected, before, "a drop in the names column does not go to the source");
  // A header drags its whole group; dropped inside another group it goes before that one.
  selectRows(4); // track indices: u_bus.valid
  key("g");
  await answerName("B");
  eq(shown(), ["[A]", "  clk", "  state", "  rst_n", "  result", "[B]", "  u_bus.valid"], "B below A");
  await dragRow(5, 3);
  eq(shown(), ["[B]", "  u_bus.valid", "[A]", "  clk", "  state", "  rst_n", "  result"], "B moved before A, whole");
  key("z", document.body, { ctrlKey: true });
  await until(() => shown()[0] === "[A]", "undone");
  eq(shown(), ["[A]", "  clk", "  state", "  rst_n", "  result", "[B]", "  u_bus.valid"], "Undo puts B back");
  // Dragged out of the names column, a row still goes to its declaration.
  const src = q("#source");
  await dragTo(rowEl(1), src);
  await until(() => st.selected != null, "a signal selected");
});

test("a session keeps the groups, their names and which are folded", async () => {
  await fresh(["clk", "rst_n", "state", "u_bus.valid"]);
  selectRows(1, 2);
  key("g");
  await answerName("ctl");
  toggleGroup(groupsOf()[0]);
  const state = JSON.parse(JSON.stringify(sessionState()));
  eq(state.groups, [{ name: "ctl", collapsed: true }], "groups in the session");
  st.tracks = []; st.selectedRows.clear();
  await restoreSession(state);
  await until(loaded, "rows read");
  eq(shown(), ["clk", "[ctl]", "u_bus.valid"], "restored folded");
  toggleGroup(groupsOf()[0]);
  eq(shown(), ["clk", "[ctl]", "  rst_n", "  state", "u_bus.valid"], "with its rows");
});

test("Ctrl+click and Shift+click select several rows; a right-click keeps them; Enter names the group", async () => {
  await fresh(["clk", "rst_n", "result", "state", "u_bus.valid"]);
  const sel = () => selectedTracks().map((t) => t.row.path.replace("tb_top.", ""));
  click(rowEl(1));
  click(rowEl(3), { ctrlKey: true });
  eq(sel(), ["rst_n", "state"], "Ctrl+click adds a row");
  click(rowEl(1), { ctrlKey: true });
  eq(sel(), ["state"], "Ctrl+click on a selected row takes it away");
  click(rowEl(3));
  click(rowEl(1), { shiftKey: true });
  eq(sel(), ["rst_n", "result", "state"], "Shift+click: the rows from the last one clicked");
  assert(rowEl(2).classList.contains("selected"), "shown selected");
  const [x, y] = center(rowEl(2));
  mouse(rowEl(2), "contextmenu", x, y);
  eq(sel(), ["rst_n", "result", "state"], "kept by a right-click on one of them");
  qa("#ctx-menu div").find((d) => /^Group rows/.test(d.textContent)).dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
  await until(() => q("#name-dialog").open, "the name dialog");
  q("#name-input").value = "mid";
  key("Enter", q("#name-input"));
  await until(() => !q("#name-dialog").open, "closed by Enter");
  await sleep(0);
  eq(shown(), ["clk", "[mid]", "  rst_n", "  result", "  state", "u_bus.valid"], "Enter is OK, not Cancel");
});

test("Ctrl+G stays Go to line, also with rows selected", async () => {
  await fresh(["clk", "rst_n"]);
  selectRows(0, 1);
  key("g", document.body, { ctrlKey: true });
  await sleep(50);
  assert(!q("#name-dialog").open, "no group dialog");
  eq(groupsOf().length, 0, "no group");
  key("Escape", q("#find-input") ?? document.body);
});
