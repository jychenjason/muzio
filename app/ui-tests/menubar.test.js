// dir: golden/basic
// args: -f run.f -top tb_top -wave sim.fst
// The menu bar: File / Edit / View / Tools hold what the toolbar had.

const tops = () => qa("#menubar .menu-top");
const topNamed = (n) => tops().find((b) => b.textContent === n);
const openPop = () => qa("#menubar .menu-pop").filter((p) => !p.hidden);
const items = (pop) => [...pop.children].filter((c) => c.tagName !== "HR").map((c) => c.textContent.trim().replace(/\s+/g, " "));

test("the menu bar lists File, Edit, View and Tools; the toolbar keeps only Radix", async () => {
  await until(() => st.info && qa("#tree .node").length > 2, "loaded");
  eq(tops().map((b) => b.textContent), ["File", "Edit", "View", "Tools", "Help"]);
  eq([...q("#toolbar").querySelectorAll(":scope > button, :scope > label > input[type=checkbox]")].length, 0, "no loose buttons or checkboxes");
  assert(q("#radix").closest("#toolbar") && !q("#radix").closest(".menu-pop"), "Radix stays on the bar");
  mouse(topNamed("File"), "mousedown", 0, 0);
  eq(openPop().length, 1, "one list open");
  eq(items(openPop()[0]), ["Open…Ctrl+O", "Load wave…", "Reload wave and RTL", "Save signals…", "Restore signals…", "Save session…Ctrl+S", "ExitCtrl+Q"]);
  const r = openPop()[0].getBoundingClientRect(), t = topNamed("File").getBoundingClientRect();
  assert(Math.abs(r.top - t.bottom) < 2 && Math.abs(r.left - t.left) < 2, `below its name (${r.left},${r.top} vs ${t.left},${t.bottom})`);
  // Pointing at another name while one is open opens that one.
  mouse(topNamed("View"), "mouseenter", 0, 0);
  eq(items(openPop()[0]), ["Source values", "Cursor sync", "Selection sync", "Scope sync", "Source onlyCtrl+J", "Messages", "Waveform"]);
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

test("File ▸ Exit, Ctrl+Q and the window's X ask first; Cancel or Esc stays, Exit exits", async () => {
  const real = [exitApp, closePrompt];
  const calls = [];
  exitApp = async () => calls.push("exit_app");
  closePrompt = async () => calls.push("close_prompt");
  try {
    const d = q("#exit-dialog");
    mouse(topNamed("File"), "mousedown", 0, 0);
    eq(items(openPop()[0]).at(-1), "ExitCtrl+Q", "Exit last in File");
    click(q("#btn-exit"));
    await until(() => d.open, "asked");
    eq(openPop().length, 0, "the menu closed");
    eq(document.activeElement, q("#exit-ok"), "Exit is the default");
    click(q("#exit-cancel"));
    await until(() => !d.open, "Cancel closes the question");
    await sleep(20);
    eq(calls, [], "Cancel stays");
    key("q", document.body, { ctrlKey: true });
    await until(() => d.open, "Ctrl+Q asks");
    d.close("cancel"); // as Esc does
    await sleep(20);
    eq(calls, [], "Esc stays");
    // The window's X: the backend's close-requested, taken by the UI (it then waits for the user).
    await window.__TAURI__.event.emit("close-requested");
    await until(() => d.open, "the X asks");
    eq(calls, ["close_prompt"], "the backend told the question is asked");
    click(q("#exit-ok"));
    await until(() => calls.includes("exit_app"), "Exit exits");
  } finally { [exitApp, closePrompt] = real; if (q("#exit-dialog").open) q("#exit-dialog").close(); }
});

test("Help ▸ About shows the logo, the version and the build", async () => {
  mouse(topNamed("Help"), "mousedown", 0, 0);
  eq(items(openPop()[0]), ["About muzio…"]);
  click(q("#btn-about"));
  const d = q("#about-dialog");
  await until(() => d.open && qa("#about-table tr").length, "About");
  const img = q("#about-dialog img");
  await until(() => img.complete && img.naturalWidth > 0, "the logo drawn");
  const row = Object.fromEntries(qa("#about-table tr").map((r) => [...r.children].map((c) => c.textContent)));
  eq(row.Version, await invoke("app_version"), "the version");
  assert(/^\d{4}-\d\d-\d\d \d\d:\d\d UTC \((release|debug)\)$/.test(row.Built), `build time: ${row.Built}`);
  assert(/^([0-9a-f]{9}\+?|unknown)$/.test(row.Commit), `commit: ${row.Commit}`);
  assert(/^linux-/.test(row.Platform) && /^2\./.test(row.Tauri) && /^v\d+/.test(row.slang), JSON.stringify(row));
  eq(row.License, "Apache-2.0");
  d.close();
});
