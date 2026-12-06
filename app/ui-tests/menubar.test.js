// dir: golden/basic
// args: -f run.f -top tb_top -wave sim.fst
// The menu bar: File / Edit / View / Tools hold what the toolbar had.

const tops = () => qa("#menubar .menu-top");
const topNamed = (n) => tops().find((b) => b.textContent === n);
const openPop = () => qa("#menubar .menu-pop").filter((p) => !p.hidden);
const items = (pop) => [...pop.children].filter((c) => c.tagName !== "HR").map((c) => c.textContent.trim().replace(/\s+/g, " "));

test("the menu bar lists File, Edit, View and Tools; the toolbar keeps only Radix", async () => {
  await until(() => st.info && qa("#tree .node").length > 2, "loaded");
  eq(tops().map((b) => b.textContent), ["File", "Edit", "View", "Tools"]);
  eq([...q("#toolbar").querySelectorAll(":scope > button, :scope > label > input[type=checkbox]")].length, 0, "no loose buttons or checkboxes");
  assert(q("#radix").closest("#toolbar") && !q("#radix").closest(".menu-pop"), "Radix stays on the bar");
  mouse(topNamed("File"), "mousedown", 0, 0);
  eq(openPop().length, 1, "one list open");
  eq(items(openPop()[0]), ["Open…Ctrl+O", "Load wave…", "Reload wave", "Save session…Ctrl+S"]);
  const r = openPop()[0].getBoundingClientRect(), t = topNamed("File").getBoundingClientRect();
  assert(Math.abs(r.top - t.bottom) < 2 && Math.abs(r.left - t.left) < 2, `below its name (${r.left},${r.top} vs ${t.left},${t.bottom})`);
  // Pointing at another name while one is open opens that one.
  mouse(topNamed("View"), "mouseenter", 0, 0);
  eq(items(openPop()[0]), ["Source values", "Cursor sync", "Selection sync", "Scope sync", "Waveform", "Messages"]);
  key("Escape");
  eq(openPop().length, 0, "Esc closes it");
  mouse(topNamed("Tools"), "mouseenter", 0, 0);
  eq(openPop().length, 0, "pointing alone opens nothing");
});

test("a View check toggles its option and closes the list; Edit follows Undo; Tools opens Settings", async () => {
  mouse(topNamed("View"), "mousedown", 0, 0);
  assert(q("#opt-annotate").checked, "values on");
  click(q("#opt-annotate"));
  assert(!q("#opt-annotate").checked, "off");
  await until(() => !openPop().length, "closed after the choice");
  await until(() => !qa("#source .ann").length, "values gone from the source");
  mouse(topNamed("View"), "mousedown", 0, 0);
  click(q("#opt-annotate"));
  await until(() => qa("#source .ann").length, "values back");
  mouse(topNamed("Edit"), "mousedown", 0, 0);
  eq(q('[data-act="undo"]').disabled, q("#btn-undo").disabled, "Undo as the toolbar's");
  click(q('[data-act="goto"]'));
  await until(() => !openPop().length, "closed");
  mouse(document.body, "mousedown", 0, 0);
  mouse(topNamed("Tools"), "mousedown", 0, 0);
  click(q("#btn-settings"));
  await until(() => q("#settings-dialog")?.open, "Settings");
  q("#settings-dialog").close();
  // A click elsewhere closes an open list.
  mouse(topNamed("File"), "mousedown", 0, 0);
  mouse(document.body, "mousedown", 5, 500);
  eq(openPop().length, 0, "closed by a click elsewhere");
});
